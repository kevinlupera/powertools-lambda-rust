//! Evaluating rules against a context.

use jiff::civil::{DateTime, Time, Weekday};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use serde_json::Value;

use crate::schema::{Action, Condition, Feature};

fn number(value: &Value) -> Option<f64> {
    value.as_f64()
}

fn equal(a: &Value, b: &Value) -> bool {
    match (number(a), number(b)) {
        (Some(x), Some(y)) => (x - y).abs() < f64::EPSILON,
        _ => a == b,
    }
}

/// `Some(ordering)` when `a` and `b` are both numbers or both strings.
fn compare(a: &Value, b: &Value) -> Option<std::cmp::Ordering> {
    match (a, b) {
        (Value::Number(_), Value::Number(_)) => number(a)?.partial_cmp(&number(b)?),
        (Value::String(x), Value::String(y)) => Some(x.cmp(y)),
        _ => None,
    }
}

/// `needle in haystack`, like Python's `in`: membership for lists, substring for strings.
fn contains(haystack: &Value, needle: &Value) -> Option<bool> {
    match haystack {
        Value::Array(items) => Some(items.iter().any(|item| equal(item, needle))),
        Value::String(text) => needle.as_str().map(|n| text.contains(n)),
        Value::Object(map) => needle.as_str().map(|n| map.contains_key(n)),
        _ => None,
    }
}

fn zoned(now: Timestamp, value: &Value) -> Option<ZonedDateTime> {
    let zone = match value.get("TIMEZONE").and_then(Value::as_str) {
        Some(name) => TimeZone::get(name).ok()?,
        None => TimeZone::UTC,
    };
    Some(now.to_zoned_datetime(zone))
}

fn parse_time(value: &Value, key: &str) -> Option<Time> {
    value.get(key)?.as_str()?.parse().ok()
}

fn weekday_name(day: Weekday) -> &'static str {
    match day {
        Weekday::Monday => "MONDAY",
        Weekday::Tuesday => "TUESDAY",
        Weekday::Wednesday => "WEDNESDAY",
        Weekday::Thursday => "THURSDAY",
        Weekday::Friday => "FRIDAY",
        Weekday::Saturday => "SATURDAY",
        Weekday::Sunday => "SUNDAY",
    }
}

/// Whether `condition` holds. A missing context key, or values that cannot be compared,
/// never match, like Powertools.
fn matches(condition: &Condition, context: &Value, now: Timestamp) -> Option<bool> {
    let b = &condition.value;
    match condition.action {
        Action::ScheduleBetweenTimeRange => {
            let current = zoned(now, b)?.time();
            let (start, end) = (parse_time(b, "START")?, parse_time(b, "END")?);
            return Some(if start <= end {
                start <= current && current <= end
            } else {
                // The range crosses midnight, such as 22:00 to 02:00.
                current >= start || current <= end
            });
        }
        Action::ScheduleBetweenDatetimeRange => {
            let current = zoned(now, b)?.datetime();
            let start: DateTime = b.get("START")?.as_str()?.parse().ok()?;
            let end: DateTime = b.get("END")?.as_str()?.parse().ok()?;
            return Some(start <= current && current <= end);
        }
        Action::ScheduleBetweenDaysOfWeek => {
            let today = weekday_name(zoned(now, b)?.weekday());
            let days = b.get("DAYS")?.as_array()?;
            return Some(
                days.iter()
                    .filter_map(Value::as_str)
                    .any(|d| d.eq_ignore_ascii_case(today)),
            );
        }
        _ => {}
    }
    let a = context.get(&condition.key)?;
    match condition.action {
        Action::Equals => Some(equal(a, b)),
        Action::NotEquals => Some(!equal(a, b)),
        Action::KeyGreaterThanValue => compare(a, b).map(std::cmp::Ordering::is_gt),
        Action::KeyGreaterThanOrEqualValue => compare(a, b).map(std::cmp::Ordering::is_ge),
        Action::KeyLessThanValue => compare(a, b).map(std::cmp::Ordering::is_lt),
        Action::KeyLessThanOrEqualValue => compare(a, b).map(std::cmp::Ordering::is_le),
        Action::StartsWith => Some(a.as_str()?.starts_with(b.as_str()?)),
        Action::EndsWith => Some(a.as_str()?.ends_with(b.as_str()?)),
        Action::KeyInValue => contains(b, a),
        Action::KeyNotInValue => contains(b, a).map(|found| !found),
        Action::ValueInKey => contains(a, b),
        Action::ValueNotInKey => contains(a, b).map(|found| !found),
        Action::AnyInValue | Action::AllInValue | Action::NoneInValue => {
            let items = a.as_array()?;
            let found: Vec<bool> = items
                .iter()
                .map(|item| contains(b, item))
                .collect::<Option<_>>()?;
            Some(match condition.action {
                Action::AnyInValue => found.iter().any(|f| *f),
                Action::AllInValue => found.iter().all(|f| *f),
                _ => !found.iter().any(|f| *f),
            })
        }
        Action::ModuloRange => {
            let value = a.as_u64().or_else(|| a.as_str()?.parse().ok())?;
            let base = b.get("BASE")?.as_u64()?;
            let (start, end) = (b.get("START")?.as_u64()?, b.get("END")?.as_u64()?);
            let rest = value.checked_rem(base)?;
            Some(start <= rest && rest <= end)
        }
        Action::ScheduleBetweenTimeRange
        | Action::ScheduleBetweenDatetimeRange
        | Action::ScheduleBetweenDaysOfWeek => None,
    }
}

/// The feature's value for `context` at `now`: the `when_match` of the first rule whose
/// conditions all match, or the default.
#[must_use]
pub fn evaluate_feature(feature: &Feature, context: &Value, now: Timestamp) -> Value {
    for rule in &feature.rules {
        let all = rule
            .conditions
            .iter()
            .all(|condition| matches(condition, context, now).unwrap_or(false));
        if all {
            tracing::debug!(rule = %rule.name, "feature flag rule matched");
            return rule.when_match.clone();
        }
    }
    feature.default.clone()
}
