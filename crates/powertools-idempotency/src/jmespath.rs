//! The part of JMESPath that Powertools users write in `event_key_jmespath` and
//! `payload_validation_jmespath`, plus Powertools' `powertools_json()` function.

use std::fmt;

use serde_json::{Map, Value};

use crate::error::IdempotencyError;

/// A parsed expression that picks the part of the event used as the idempotency key.
///
/// Supported, which covers the Powertools docs examples:
///
/// - field paths: `body`, `requestContext.requestId`, `"quoted-key".id`
/// - array indexes: `Records[0].messageId`
/// - multi-select lists and hashes: `[user_id, product_id]`, `{user: user_id, id: id}`
/// - `powertools_json(expr)`, which parses a JSON string such as an API Gateway `body`:
///   `powertools_json(body).[user_id, product_id]`
///
/// Anything else (filters, slices, other functions) is rejected when the expression is parsed.
///
/// ```
/// use powertools_idempotency::KeyPath;
/// use serde_json::json;
///
/// let path = KeyPath::parse("powertools_json(body).[user, product]").unwrap();
/// let event = json!({"body": "{\"user\": \"u1\", \"product\": \"p9\", \"qty\": 2}"});
/// assert_eq!(path.search(&event), json!(["u1", "p9"]));
/// ```
#[derive(Clone, PartialEq)]
pub struct KeyPath {
    source: String,
    expr: Expr,
}

impl fmt::Debug for KeyPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("KeyPath").field(&self.source).finish()
    }
}

impl fmt::Display for KeyPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.source)
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Expr {
    Field(String),
    Index(i64),
    /// `left.right` or `left[index]`: evaluate `right` on the result of `left`.
    Pipe(Box<Expr>, Box<Expr>),
    List(Vec<Expr>),
    Hash(Vec<(String, Expr)>),
    PowertoolsJson(Box<Expr>),
}

impl KeyPath {
    /// Parses `source`.
    ///
    /// # Errors
    ///
    /// [`IdempotencyError::InvalidExpression`] for syntax outside the supported subset.
    pub fn parse(source: &str) -> Result<Self, IdempotencyError> {
        let mut parser = Parser {
            chars: source.chars().collect(),
            pos: 0,
        };
        let expr = parser
            .expression()
            .and_then(|expr| {
                parser.skip_ws();
                if parser.pos == parser.chars.len() {
                    Ok(expr)
                } else {
                    Err(format!("unexpected `{}`", parser.chars[parser.pos]))
                }
            })
            .map_err(|reason| IdempotencyError::InvalidExpression {
                expression: source.to_string(),
                reason,
            })?;
        Ok(Self {
            source: source.to_string(),
            expr,
        })
    }

    /// Evaluates the expression against `value`. Missing fields give `null`, like JMESPath.
    #[must_use]
    pub fn search(&self, value: &Value) -> Value {
        eval(&self.expr, value)
    }
}

fn eval(expr: &Expr, value: &Value) -> Value {
    match expr {
        Expr::Field(name) => value.get(name).cloned().unwrap_or(Value::Null),
        Expr::Index(index) => match value {
            Value::Array(items) => {
                let len = i64::try_from(items.len()).unwrap_or(i64::MAX);
                let position = if *index < 0 { len + index } else { *index };
                usize::try_from(position)
                    .ok()
                    .and_then(|p| items.get(p))
                    .cloned()
                    .unwrap_or(Value::Null)
            }
            _ => Value::Null,
        },
        Expr::Pipe(left, right) => {
            let left = eval(left, value);
            if left.is_null() {
                Value::Null
            } else {
                eval(right, &left)
            }
        }
        Expr::List(items) => {
            if value.is_null() {
                return Value::Null;
            }
            Value::Array(items.iter().map(|item| eval(item, value)).collect())
        }
        Expr::Hash(entries) => {
            if value.is_null() {
                return Value::Null;
            }
            let mut map = Map::new();
            for (key, item) in entries {
                map.insert(key.clone(), eval(item, value));
            }
            Value::Object(map)
        }
        Expr::PowertoolsJson(inner) => match eval(inner, value) {
            Value::String(text) => serde_json::from_str(&text).unwrap_or(Value::Null),
            _ => Value::Null,
        },
    }
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
}

type ParseResult<T> = Result<T, String>;

impl Parser {
    fn skip_ws(&mut self) {
        while self.chars.get(self.pos).is_some_and(|c| c.is_whitespace()) {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<char> {
        self.skip_ws();
        self.chars.get(self.pos).copied()
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, c: char) -> ParseResult<()> {
        if self.eat(c) {
            Ok(())
        } else {
            Err(format!("expected `{c}`"))
        }
    }

    /// `expression := primary ( "." step | "[" number "]" )*`
    fn expression(&mut self) -> ParseResult<Expr> {
        let mut expr = self.primary()?;
        loop {
            if self.eat('.') {
                let step = self.step()?;
                expr = Expr::Pipe(Box::new(expr), Box::new(step));
            } else if self.peek() == Some('[') && self.is_index_ahead() {
                self.pos += 1;
                let index = self.number()?;
                self.expect(']')?;
                expr = Expr::Pipe(Box::new(expr), Box::new(Expr::Index(index)));
            } else {
                return Ok(expr);
            }
        }
    }

    /// What may follow a dot: an identifier, a function call or a multi-select.
    fn step(&mut self) -> ParseResult<Expr> {
        match self.peek() {
            Some('[') => self.list(),
            Some('{') => self.hash(),
            _ => self.identifier_or_call(),
        }
    }

    fn primary(&mut self) -> ParseResult<Expr> {
        match self.peek() {
            Some('[') if self.is_index_ahead() => {
                self.pos += 1;
                let index = self.number()?;
                self.expect(']')?;
                Ok(Expr::Index(index))
            }
            Some('[') => self.list(),
            Some('{') => self.hash(),
            Some(_) => self.identifier_or_call(),
            None => Err("empty expression".into()),
        }
    }

    fn is_index_ahead(&self) -> bool {
        let mut i = self.pos + 1;
        while self.chars.get(i).is_some_and(|c| c.is_whitespace()) {
            i += 1;
        }
        self.chars
            .get(i)
            .is_some_and(|c| c.is_ascii_digit() || *c == '-')
    }

    fn number(&mut self) -> ParseResult<i64> {
        self.skip_ws();
        let start = self.pos;
        if self.chars.get(self.pos) == Some(&'-') {
            self.pos += 1;
        }
        while self.chars.get(self.pos).is_some_and(char::is_ascii_digit) {
            self.pos += 1;
        }
        let text: String = self.chars[start..self.pos].iter().collect();
        text.parse()
            .map_err(|_| format!("`{text}` is not an index; slices and filters are not supported"))
    }

    fn list(&mut self) -> ParseResult<Expr> {
        self.expect('[')?;
        let mut items = vec![self.expression()?];
        while self.eat(',') {
            items.push(self.expression()?);
        }
        self.expect(']')?;
        Ok(Expr::List(items))
    }

    fn hash(&mut self) -> ParseResult<Expr> {
        self.expect('{')?;
        let mut entries = Vec::new();
        loop {
            let key = self.identifier()?;
            self.expect(':')?;
            entries.push((key, self.expression()?));
            if !self.eat(',') {
                break;
            }
        }
        self.expect('}')?;
        Ok(Expr::Hash(entries))
    }

    fn identifier(&mut self) -> ParseResult<String> {
        if self.eat('"') {
            let mut name = String::new();
            loop {
                match self.chars.get(self.pos) {
                    Some('"') => {
                        self.pos += 1;
                        return Ok(name);
                    }
                    Some('\\') => {
                        let escaped = self.chars.get(self.pos + 1).copied();
                        let Some(escaped) = escaped else {
                            return Err("unterminated quoted identifier".into());
                        };
                        name.push(escaped);
                        self.pos += 2;
                    }
                    Some(c) => {
                        name.push(*c);
                        self.pos += 1;
                    }
                    None => return Err("unterminated quoted identifier".into()),
                }
            }
        }
        self.skip_ws();
        let start = self.pos;
        while self
            .chars
            .get(self.pos)
            .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_')
        {
            self.pos += 1;
        }
        if start == self.pos {
            return Err(match self.chars.get(self.pos) {
                Some(c) => format!(
                    "unexpected `{c}`; only fields, indexes, multi-selects and powertools_json() are supported"
                ),
                None => "expression ends too early".into(),
            });
        }
        if self.chars[start].is_ascii_digit() {
            return Err("identifiers cannot start with a digit".into());
        }
        Ok(self.chars[start..self.pos].iter().collect())
    }

    fn identifier_or_call(&mut self) -> ParseResult<Expr> {
        let quoted = self.peek() == Some('"');
        let name = self.identifier()?;
        if !quoted && self.peek() == Some('(') {
            if name != "powertools_json" {
                return Err(format!(
                    "function `{name}` is not supported; only powertools_json()"
                ));
            }
            self.pos += 1;
            let inner = self.expression()?;
            self.expect(')')?;
            return Ok(Expr::PowertoolsJson(Box::new(inner)));
        }
        Ok(Expr::Field(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn search(expr: &str, value: &Value) -> Value {
        KeyPath::parse(expr)
            .map(|p| p.search(value))
            .unwrap_or(json!("PARSE ERROR"))
    }

    #[test]
    fn paths_indexes_and_selects() {
        let event = json!({
            "requestContext": {"requestId": "r1"},
            "Records": [{"messageId": "m1"}, {"messageId": "m2"}],
            "user_id": "u", "product_id": "p",
            "dash-key": {"id": 7}
        });
        assert_eq!(search("requestContext.requestId", &event), json!("r1"));
        assert_eq!(search("Records[1].messageId", &event), json!("m2"));
        assert_eq!(search("Records[-1].messageId", &event), json!("m2"));
        assert_eq!(search("[user_id, product_id]", &event), json!(["u", "p"]));
        assert_eq!(
            search("{u: user_id, p: product_id}", &event),
            json!({"u": "u", "p": "p"})
        );
        assert_eq!(search("\"dash-key\".id", &event), json!(7));
        assert_eq!(search("missing.deeper", &event), Value::Null);
        assert_eq!(search("missing.[a, b]", &event), Value::Null);
    }

    #[test]
    fn powertools_json_parses_bodies() {
        let event = json!({"body": "{\"order\": {\"id\": 5}}"});
        assert_eq!(search("powertools_json(body).order.id", &event), json!(5));
        assert_eq!(
            search("powertools_json(body)", &event),
            json!({"order": {"id": 5}})
        );
        assert_eq!(search("powertools_json(nope)", &event), Value::Null);
    }

    #[test]
    fn unsupported_syntax_is_rejected() {
        for bad in [
            "Records[*].id",
            "a[?b == `1`]",
            "length(a)",
            "a[0:2]",
            "",
            "a.",
            "a | b",
        ] {
            assert!(KeyPath::parse(bad).is_err(), "{bad} should be rejected");
        }
    }
}
