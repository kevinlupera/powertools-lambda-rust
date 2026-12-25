//! How a value is erased: the default `*****`, a mask that keeps the length, a fixed text, or a
//! regular expression.

use regex::Regex;
use serde_json::Value;

use crate::error::DataMaskingError;

/// What every erased value becomes by default.
pub const DATA_MASKING_STRING: &str = "*****";

/// Characters that a dynamic mask keeps, so `1234-5678 9012` stays readable as a shape.
const PRESERVE_CHARS: [char; 4] = ['-', '_', '.', ' '];

#[derive(Debug, Clone)]
enum Kind {
    Default,
    Dynamic,
    Custom(String),
    Regex { regex: Regex, replacement: String },
}

/// How to erase a value. The same rules as Powertools for Python:
///
/// - [`Mask::default`]: the value becomes `"*****"`; a list becomes a list of `"*****"`.
/// - [`Mask::dynamic`]: every character becomes `*` except `-`, `_`, `.` and spaces, so
///   `"1234 5678"` becomes `"**** ****"`.
/// - [`Mask::custom`]: the value becomes the given text, cut to the value's length when the
///   text is longer.
/// - [`Mask::regex`]: replaces what the pattern matches with `format`, where `\1` or `\g<1>`
///   keep a captured group. A value the pattern does not match is masked like
///   [`Mask::dynamic`], so nothing leaks by mistake.
///
/// Except for the default, numbers and booleans are masked as their text (`30` becomes
/// `"**"`), and objects and lists keep their shape with each value masked.
#[derive(Debug, Clone)]
pub struct Mask {
    kind: Kind,
}

impl Default for Mask {
    fn default() -> Self {
        Self {
            kind: Kind::Default,
        }
    }
}

impl Mask {
    /// Keeps the length and the `-`, `_`, `.` and space characters.
    #[must_use]
    pub fn dynamic() -> Self {
        Self {
            kind: Kind::Dynamic,
        }
    }

    /// Replaces the value with `text`.
    #[must_use]
    pub fn custom(text: impl Into<String>) -> Self {
        Self {
            kind: Kind::Custom(text.into()),
        }
    }

    /// Replaces what `pattern` matches with `format`. `format` uses Python's syntax, as in
    /// Powertools: `\1` or `\g<1>` for a group, `\g<name>` for a named group.
    ///
    /// # Errors
    ///
    /// [`DataMaskingError::InvalidRegex`] when the pattern does not compile. Patterns use the
    /// `regex` crate's syntax, which has no look-around or back-references.
    pub fn regex(pattern: &str, format: &str) -> Result<Self, DataMaskingError> {
        let regex = Regex::new(pattern)
            .map_err(|error| DataMaskingError::InvalidRegex(error.to_string()))?;
        Ok(Self {
            kind: Kind::Regex {
                regex,
                replacement: python_replacement(format),
            },
        })
    }

    /// Erases `value` with this mask.
    #[must_use]
    pub fn apply(&self, value: &Value) -> Value {
        match (&self.kind, value) {
            (Kind::Default, Value::Array(items)) => {
                Value::Array(vec![Value::from(DATA_MASKING_STRING); items.len()])
            }
            (Kind::Default, _) | (_, Value::Null) => Value::from(DATA_MASKING_STRING),
            (_, Value::Object(map)) => Value::Object(
                map.iter()
                    .map(|(key, value)| (key.clone(), self.apply(value)))
                    .collect(),
            ),
            (_, Value::Array(items)) => Value::Array(items.iter().map(|v| self.apply(v)).collect()),
            (_, Value::String(text)) => Value::String(self.mask_text(text)),
            (_, Value::Number(number)) => Value::String(self.mask_text(&number.to_string())),
            (_, Value::Bool(flag)) => {
                Value::String(self.mask_text(if *flag { "True" } else { "False" }))
            }
        }
    }

    fn mask_text(&self, text: &str) -> String {
        match &self.kind {
            Kind::Default => DATA_MASKING_STRING.to_string(),
            Kind::Dynamic => dynamic(text),
            Kind::Custom(custom) => {
                let length = text.chars().count();
                if custom.chars().count() >= length {
                    custom.chars().take(length).collect()
                } else {
                    custom.clone()
                }
            }
            Kind::Regex { regex, replacement } => {
                if regex.is_match(text) {
                    regex.replace_all(text, replacement.as_str()).into_owned()
                } else {
                    dynamic(text)
                }
            }
        }
    }
}

fn dynamic(text: &str) -> String {
    text.chars()
        .map(|c| if PRESERVE_CHARS.contains(&c) { c } else { '*' })
        .collect()
}

/// Turns a Python `re.sub` template into a `regex` crate replacement.
fn python_replacement(format: &str) -> String {
    let mut out = String::with_capacity(format.len());
    let mut chars = format.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '$' => out.push_str("$$"),
            '\\' => match chars.peek().copied() {
                Some(d) if d.is_ascii_digit() => {
                    let mut group = String::new();
                    while let Some(&d) = chars.peek() {
                        if !d.is_ascii_digit() || group.len() == 2 {
                            break;
                        }
                        group.push(d);
                        chars.next();
                    }
                    out.push_str("${");
                    out.push_str(&group);
                    out.push('}');
                }
                Some('g') => {
                    chars.next();
                    if chars.peek() == Some(&'<') {
                        chars.next();
                        let name: String = chars.by_ref().take_while(|&c| c != '>').collect();
                        out.push_str("${");
                        out.push_str(&name);
                        out.push('}');
                    } else {
                        out.push_str("\\g");
                    }
                }
                Some('n') => {
                    chars.next();
                    out.push('\n');
                }
                Some('t') => {
                    chars.next();
                    out.push('\t');
                }
                Some('\\') => {
                    chars.next();
                    out.push('\\');
                }
                _ => out.push('\\'),
            },
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn python_templates_become_regex_replacements() {
        assert_eq!(python_replacement(r"\1****\3"), "${1}****${3}");
        assert_eq!(python_replacement(r"\g<user>@\g<2>"), "${user}@${2}");
        assert_eq!(python_replacement("cost: $5"), "cost: $$5");
    }

    #[test]
    fn masks_like_powertools_python() {
        assert_eq!(Mask::default().apply(&json!(30)), json!("*****"));
        assert_eq!(
            Mask::default().apply(&json!(["a", {"b": 1}])),
            json!(["*****", "*****"])
        );
        assert_eq!(Mask::default().apply(&json!({"b": 1})), json!("*****"));
        assert_eq!(Mask::dynamic().apply(&json!(30)), json!("**"));
        assert_eq!(
            Mask::dynamic().apply(&json!("123 Main St.")),
            json!("*** **** **.")
        );
        assert_eq!(Mask::dynamic().apply(&json!(true)), json!("****"));
        assert_eq!(Mask::dynamic().apply(&json!(null)), json!("*****"));
        assert_eq!(Mask::custom("xxx").apply(&json!("12345")), json!("xxx"));
        assert_eq!(Mask::custom("Masked").apply(&json!("ab")), json!("Ma"));
        assert_eq!(
            Mask::custom("XX").apply(&json!({"a": "1234", "b": [5]})),
            json!({"a": "XX", "b": ["X"]})
        );
        let Ok(email) = Mask::regex("(.)(.*)(@.*)", r"\1****\3") else {
            unreachable!()
        };
        assert_eq!(
            email.apply(&json!("janedoe@example.com")),
            json!("j****@example.com")
        );
        assert_eq!(email.apply(&json!("not an email")), json!("*** ** *****"));
    }
}
