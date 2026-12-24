//! The Powertools feature flags document, parsed and checked.

use serde_json::{Map, Value};

use crate::error::FeatureFlagsError;

/// Every condition action of the Powertools schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Action {
    /// `a == b`.
    Equals,
    /// `a != b`.
    NotEquals,
    /// `a > b`.
    KeyGreaterThanValue,
    /// `a >= b`.
    KeyGreaterThanOrEqualValue,
    /// `a < b`.
    KeyLessThanValue,
    /// `a <= b`.
    KeyLessThanOrEqualValue,
    /// `a` starts with `b`.
    StartsWith,
    /// `a` ends with `b`.
    EndsWith,
    /// `a` is in `b` (also the legacy `IN`).
    KeyInValue,
    /// `a` is not in `b` (also the legacy `NOT_IN`).
    KeyNotInValue,
    /// `b` is in `a`.
    ValueInKey,
    /// `b` is not in `a`.
    ValueNotInKey,
    /// Any item of `a` is in `b`.
    AnyInValue,
    /// Every item of `a` is in `b`.
    AllInValue,
    /// No item of `a` is in `b`.
    NoneInValue,
    /// The current time of day is between `START` and `END` (`HH:MM`) in `TIMEZONE`.
    ScheduleBetweenTimeRange,
    /// The current date and time is between `START` and `END` in `TIMEZONE`.
    ScheduleBetweenDatetimeRange,
    /// Today, in `TIMEZONE`, is one of `DAYS`.
    ScheduleBetweenDaysOfWeek,
    /// `START <= a % BASE <= END`, for percentage rollouts.
    ModuloRange,
}

impl Action {
    /// Parses the action name used in the document.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "EQUALS" => Self::Equals,
            "NOT_EQUALS" => Self::NotEquals,
            "KEY_GREATER_THAN_VALUE" => Self::KeyGreaterThanValue,
            "KEY_GREATER_THAN_OR_EQUAL_VALUE" => Self::KeyGreaterThanOrEqualValue,
            "KEY_LESS_THAN_VALUE" => Self::KeyLessThanValue,
            "KEY_LESS_THAN_OR_EQUAL_VALUE" => Self::KeyLessThanOrEqualValue,
            "STARTSWITH" => Self::StartsWith,
            "ENDSWITH" => Self::EndsWith,
            "KEY_IN_VALUE" | "IN" => Self::KeyInValue,
            "KEY_NOT_IN_VALUE" | "NOT_IN" => Self::KeyNotInValue,
            "VALUE_IN_KEY" => Self::ValueInKey,
            "VALUE_NOT_IN_KEY" => Self::ValueNotInKey,
            "ANY_IN_VALUE" => Self::AnyInValue,
            "ALL_IN_VALUE" => Self::AllInValue,
            "NONE_IN_VALUE" => Self::NoneInValue,
            "SCHEDULE_BETWEEN_TIME_RANGE" => Self::ScheduleBetweenTimeRange,
            "SCHEDULE_BETWEEN_DATETIME_RANGE" => Self::ScheduleBetweenDatetimeRange,
            "SCHEDULE_BETWEEN_DAYS_OF_WEEK" => Self::ScheduleBetweenDaysOfWeek,
            "MODULO_RANGE" => Self::ModuloRange,
            _ => return None,
        })
    }
}

/// One condition of a rule.
#[derive(Debug, Clone, PartialEq)]
pub struct Condition {
    /// What to compare.
    pub action: Action,
    /// The context key, or `CURRENT_TIME`, `CURRENT_DATETIME` or `CURRENT_DAY_OF_WEEK`.
    pub key: String,
    /// The value to compare with.
    pub value: Value,
}

/// A rule: when every condition matches, the feature is `when_match`.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    /// The rule's name.
    pub name: String,
    /// The feature's value when the rule matches.
    pub when_match: Value,
    /// Conditions that must all match.
    pub conditions: Vec<Condition>,
}

/// One feature.
#[derive(Debug, Clone, PartialEq)]
pub struct Feature {
    /// The feature's value when no rule matches.
    pub default: Value,
    /// Whether the feature is a boolean (the default) or any JSON value.
    pub boolean_type: bool,
    /// Rules in the order they appear in the document.
    pub rules: Vec<Rule>,
}

fn schema_error(feature: &str, reason: impl Into<String>) -> FeatureFlagsError {
    FeatureFlagsError::Schema {
        feature: feature.to_string(),
        reason: reason.into(),
    }
}

fn check_time_value(feature: &str, value: &Value, needs: &[&str]) -> Result<(), FeatureFlagsError> {
    let Some(object) = value.as_object() else {
        return Err(schema_error(
            feature,
            "a schedule condition needs an object value",
        ));
    };
    for key in needs {
        if !object.contains_key(*key) {
            return Err(schema_error(
                feature,
                format!("a schedule condition needs {key}"),
            ));
        }
    }
    if let Some(zone) = object.get("TIMEZONE") {
        let zone = zone.as_str().unwrap_or_default();
        if jiff::tz::TimeZone::get(zone).is_err() {
            return Err(schema_error(feature, format!("unknown time zone {zone:?}")));
        }
    }
    Ok(())
}

fn parse_condition(feature: &str, raw: &Value) -> Result<Condition, FeatureFlagsError> {
    let object = raw
        .as_object()
        .ok_or_else(|| schema_error(feature, "each condition must be an object"))?;
    let action_name = object
        .get("action")
        .and_then(Value::as_str)
        .ok_or_else(|| schema_error(feature, "a condition needs an action"))?;
    let action = Action::parse(action_name)
        .ok_or_else(|| schema_error(feature, format!("unknown action {action_name}")))?;
    let key = object
        .get("key")
        .and_then(Value::as_str)
        .filter(|k| !k.is_empty())
        .ok_or_else(|| schema_error(feature, "a condition needs a key"))?
        .to_string();
    let value = object
        .get("value")
        .cloned()
        .ok_or_else(|| schema_error(feature, "a condition needs a value"))?;
    match action {
        Action::ScheduleBetweenTimeRange | Action::ScheduleBetweenDatetimeRange => {
            check_time_value(feature, &value, &["START", "END"])?;
        }
        Action::ScheduleBetweenDaysOfWeek => check_time_value(feature, &value, &["DAYS"])?,
        Action::ModuloRange => {
            let numbers = ["BASE", "START", "END"]
                .iter()
                .all(|k| value.get(*k).and_then(Value::as_u64).is_some());
            if !numbers || value.get("BASE").and_then(Value::as_u64) == Some(0) {
                return Err(schema_error(
                    feature,
                    "MODULO_RANGE needs whole numbers BASE (not 0), START and END",
                ));
            }
        }
        _ => {}
    }
    Ok(Condition { action, key, value })
}

fn parse_feature(name: &str, raw: &Value) -> Result<Feature, FeatureFlagsError> {
    let object = raw
        .as_object()
        .ok_or_else(|| schema_error(name, "a feature must be an object"))?;
    let default = object
        .get("default")
        .cloned()
        .ok_or_else(|| schema_error(name, "a feature needs a default"))?;
    let boolean_type = match object.get("boolean_type") {
        None => true,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err(schema_error(name, "boolean_type must be true or false")),
    };
    if boolean_type && !default.is_boolean() {
        return Err(schema_error(
            name,
            "a boolean feature needs a true or false default",
        ));
    }
    let mut rules = Vec::new();
    if let Some(raw_rules) = object.get("rules") {
        let raw_rules = raw_rules
            .as_object()
            .ok_or_else(|| schema_error(name, "rules must be an object keyed by rule name"))?;
        for (rule_name, raw_rule) in raw_rules {
            let when_match = raw_rule
                .get("when_match")
                .cloned()
                .ok_or_else(|| schema_error(name, format!("rule {rule_name} needs when_match")))?;
            if boolean_type && !when_match.is_boolean() {
                return Err(schema_error(
                    name,
                    format!(
                        "rule {rule_name} of a boolean feature needs a true or false when_match"
                    ),
                ));
            }
            let conditions = raw_rule
                .get("conditions")
                .and_then(Value::as_array)
                .filter(|c| !c.is_empty())
                .ok_or_else(|| {
                    schema_error(name, format!("rule {rule_name} needs a list of conditions"))
                })?
                .iter()
                .map(|c| parse_condition(name, c))
                .collect::<Result<Vec<_>, _>>()?;
            rules.push(Rule {
                name: rule_name.clone(),
                when_match,
                conditions,
            });
        }
    }
    Ok(Feature {
        default,
        boolean_type,
        rules,
    })
}

/// A checked feature flags document, in the Powertools schema. Rule order follows the
/// document, because `serde_json` keeps object order in this workspace.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Features {
    features: Vec<(String, Feature)>,
}

impl Features {
    /// Parses and checks `document`, a JSON object of features.
    ///
    /// # Errors
    ///
    /// [`FeatureFlagsError::Schema`] naming the feature and what is wrong with it.
    pub fn parse(document: &Value) -> Result<Self, FeatureFlagsError> {
        let object: &Map<String, Value> = document.as_object().ok_or_else(|| {
            schema_error(
                "(document)",
                "the feature flags document must be a JSON object",
            )
        })?;
        let features = object
            .iter()
            .map(|(name, raw)| parse_feature(name, raw).map(|f| (name.clone(), f)))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self { features })
    }

    /// The feature called `name`.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Feature> {
        self.features
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, f)| f)
    }

    /// Every feature, in document order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Feature)> {
        self.features.iter().map(|(n, f)| (n.as_str(), f))
    }
}
