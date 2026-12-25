//! The JSONPath subset that Powertools data masking accepts to pick fields, evaluated over
//! `serde_json::Value`.
//!
//! Supported: `name`, `a.b`, `$.a`, `*`, `[*]`, `[0]`, `[-1]`, `['name']`, recursive descent
//! (`a..name`) and filters on lists (`[?(@.postcode > 12000)]`, `[?(@.active)]`) with `==`,
//! `!=`, `<`, `<=`, `>` and `>=` against numbers, strings, `true`, `false` and `null`.

use std::fmt;

use serde_json::Value;

use crate::error::DataMaskingError;

#[derive(Debug, Clone, PartialEq)]
enum Selector {
    Name(String),
    Wildcard,
    Index(i64),
    Filter(Filter),
}

#[derive(Debug, Clone, PartialEq)]
struct Segment {
    recursive: bool,
    selector: Selector,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Debug, Clone, PartialEq)]
struct Filter {
    /// Keys after `@`, empty for `@` itself.
    path: Vec<String>,
    comparison: Option<(Op, Value)>,
}

/// One step of a location: an object key or a list index.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Step {
    Key(String),
    Index(usize),
}

/// A parsed field expression such as `address[*].street`.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldPath {
    text: String,
    segments: Vec<Segment>,
}

impl fmt::Display for FieldPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl FieldPath {
    /// Parses `expression`. A leading `$` or `$.` is optional.
    ///
    /// # Errors
    ///
    /// [`DataMaskingError::InvalidExpression`] when the expression is not in the supported
    /// subset.
    pub fn parse(expression: &str) -> Result<Self, DataMaskingError> {
        let invalid = |reason: &str| DataMaskingError::InvalidExpression {
            expression: expression.to_string(),
            reason: reason.to_string(),
        };
        let chars: Vec<char> = expression.trim().chars().collect();
        let mut i = 0;
        if chars.first() == Some(&'$') {
            i = 1;
        }
        let mut segments = Vec::new();
        let mut first = true;
        while i < chars.len() {
            let mut recursive = false;
            if chars[i] == '.' {
                if chars.get(i + 1) == Some(&'.') {
                    recursive = true;
                    i += 2;
                } else {
                    i += 1;
                }
            } else if chars[i] != '[' && !(first && i == 0) {
                return Err(invalid("expected '.' or '[' between fields"));
            }
            if i >= chars.len() {
                return Err(invalid("ends with '.'"));
            }
            let selector = if chars[i] == '[' {
                let end = closing_bracket(&chars, i).ok_or_else(|| invalid("unclosed '['"))?;
                let inner: String = chars[i + 1..end].iter().collect();
                i = end + 1;
                parse_bracket(inner.trim()).map_err(|reason| invalid(&reason))?
            } else {
                let start = i;
                while i < chars.len() && chars[i] != '.' && chars[i] != '[' {
                    i += 1;
                }
                let name: String = chars[start..i].iter().collect();
                let name = name.trim();
                if name.is_empty() {
                    return Err(invalid("empty field name"));
                }
                if name == "*" {
                    Selector::Wildcard
                } else {
                    Selector::Name(name.to_string())
                }
            };
            segments.push(Segment {
                recursive,
                selector,
            });
            first = false;
        }
        if segments.is_empty() {
            return Err(invalid("selects no field"));
        }
        Ok(Self {
            text: expression.to_string(),
            segments,
        })
    }

    /// The locations in `data` that the expression selects, deepest first.
    pub(crate) fn find(&self, data: &Value) -> Vec<Vec<Step>> {
        let mut current: Vec<(Vec<Step>, &Value)> = vec![(Vec::new(), data)];
        for segment in &self.segments {
            let mut next = Vec::new();
            for (location, value) in current {
                if segment.recursive {
                    let mut stack = vec![(location, value)];
                    while let Some((location, value)) = stack.pop() {
                        select(&segment.selector, &location, value, &mut next);
                        for (step, child) in children(value) {
                            let mut child_location = location.clone();
                            child_location.push(step);
                            stack.push((child_location, child));
                        }
                    }
                } else {
                    select(&segment.selector, &location, value, &mut next);
                }
            }
            current = next;
        }
        let mut found: Vec<Vec<Step>> = current.into_iter().map(|(location, _)| location).collect();
        found.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
        found.dedup();
        found
    }
}

fn closing_bracket(chars: &[char], open: usize) -> Option<usize> {
    let mut quote: Option<char> = None;
    let mut depth = 0;
    for (offset, &c) in chars[open..].iter().enumerate() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '\'' | '"') => quote = Some(c),
            (None, '[') => depth += 1,
            (None, ']') => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + offset);
                }
            }
            _ => {}
        }
    }
    None
}

fn unquote(text: &str) -> Option<&str> {
    let quoted = |q: char| text.len() >= 2 && text.starts_with(q) && text.ends_with(q);
    (quoted('\'') || quoted('"')).then(|| &text[1..text.len() - 1])
}

fn parse_bracket(inner: &str) -> Result<Selector, String> {
    if inner == "*" {
        return Ok(Selector::Wildcard);
    }
    if let Some(name) = unquote(inner) {
        return Ok(Selector::Name(name.to_string()));
    }
    if let Some(filter) = inner.strip_prefix('?') {
        return parse_filter(filter.trim()).map(Selector::Filter);
    }
    inner
        .parse::<i64>()
        .map(Selector::Index)
        .map_err(|_| format!("unsupported selector [{inner}]"))
}

fn parse_filter(text: &str) -> Result<Filter, String> {
    let text = text
        .strip_prefix('(')
        .and_then(|t| t.strip_suffix(')'))
        .unwrap_or(text)
        .trim();
    let operators = [
        ("==", Op::Eq),
        ("!=", Op::Ne),
        ("<=", Op::Le),
        (">=", Op::Ge),
        ("<", Op::Lt),
        (">", Op::Gt),
        ("=", Op::Eq),
    ];
    let found = operators
        .iter()
        .filter_map(|(symbol, op)| text.find(symbol).map(|at| (at, *symbol, *op)))
        .min_by_key(|(at, symbol, _)| (*at, std::cmp::Reverse(symbol.len())));
    let (left, comparison) = match found {
        Some((at, symbol, op)) => {
            let right = text[at + symbol.len()..].trim();
            (text[..at].trim(), Some((op, parse_literal(right)?)))
        }
        None => (text, None),
    };
    let left = left.strip_prefix('@').unwrap_or(left);
    let path = left
        .split('.')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(String::from)
        .collect();
    Ok(Filter { path, comparison })
}

fn parse_literal(text: &str) -> Result<Value, String> {
    if let Some(inner) = unquote(text) {
        return Ok(Value::String(inner.to_string()));
    }
    match text {
        "true" | "True" => Ok(Value::Bool(true)),
        "false" | "False" => Ok(Value::Bool(false)),
        "null" | "None" => Ok(Value::Null),
        _ => serde_json::from_str::<serde_json::Number>(text)
            .map(Value::Number)
            .map_err(|_| format!("unsupported value {text} in filter")),
    }
}

fn children(value: &Value) -> Vec<(Step, &Value)> {
    match value {
        Value::Object(map) => map.iter().map(|(k, v)| (Step::Key(k.clone()), v)).collect(),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .map(|(i, v)| (Step::Index(i), v))
            .collect(),
        _ => Vec::new(),
    }
}

fn select<'a>(
    selector: &Selector,
    location: &[Step],
    value: &'a Value,
    out: &mut Vec<(Vec<Step>, &'a Value)>,
) {
    let mut push = |step: Step, child: &'a Value| {
        let mut child_location = location.to_vec();
        child_location.push(step);
        out.push((child_location, child));
    };
    match (selector, value) {
        (Selector::Name(name), Value::Object(map)) => {
            if let Some(child) = map.get(name) {
                push(Step::Key(name.clone()), child);
            }
        }
        (Selector::Wildcard, _) => {
            for (step, child) in children(value) {
                push(step, child);
            }
        }
        (Selector::Index(index), Value::Array(items)) => {
            let len = i64::try_from(items.len()).unwrap_or(i64::MAX);
            let resolved = if *index < 0 { len + index } else { *index };
            if let Ok(i) = usize::try_from(resolved)
                && let Some(child) = items.get(i)
            {
                push(Step::Index(i), child);
            }
        }
        (Selector::Filter(filter), Value::Array(items)) => {
            for (i, item) in items.iter().enumerate() {
                if filter.matches(item) {
                    push(Step::Index(i), item);
                }
            }
        }
        _ => {}
    }
}

impl Filter {
    fn matches(&self, item: &Value) -> bool {
        let mut current = item;
        for key in &self.path {
            match current.get(key) {
                Some(next) => current = next,
                None => return false,
            }
        }
        let Some((op, expected)) = &self.comparison else {
            return !matches!(current, Value::Null | Value::Bool(false));
        };
        let ordering = match (current, expected) {
            (Value::Number(a), Value::Number(b)) => match (a.as_f64(), b.as_f64()) {
                (Some(a), Some(b)) => a.partial_cmp(&b),
                _ => None,
            },
            (Value::String(a), Value::String(b)) => Some(a.cmp(b)),
            (a, b) if a == b => Some(std::cmp::Ordering::Equal),
            _ => None,
        };
        match (op, ordering) {
            (Op::Ne, None) => true,
            (_, None) => false,
            (Op::Eq, Some(o)) => o.is_eq(),
            (Op::Ne, Some(o)) => o.is_ne(),
            (Op::Lt, Some(o)) => o.is_lt(),
            (Op::Le, Some(o)) => o.is_le(),
            (Op::Gt, Some(o)) => o.is_gt(),
            (Op::Ge, Some(o)) => o.is_ge(),
        }
    }
}

/// The value at `location`, for writing.
pub(crate) fn get_mut<'a>(data: &'a mut Value, location: &[Step]) -> Option<&'a mut Value> {
    let mut current = data;
    for step in location {
        current = match (step, current) {
            (Step::Key(key), Value::Object(map)) => map.get_mut(key)?,
            (Step::Index(i), Value::Array(items)) => items.get_mut(*i)?,
            _ => return None,
        };
    }
    Some(current)
}
