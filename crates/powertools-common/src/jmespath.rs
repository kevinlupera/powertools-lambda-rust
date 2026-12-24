//! The part of JMESPath that Powertools users write in `event_key_jmespath`, validation
//! envelopes and feature flag contexts, plus Powertools' own functions.

use std::fmt;
use std::io::Read as _;

use base64::Engine as _;
use serde_json::{Map, Value};

/// An expression outside the supported subset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyPathError {
    /// The expression.
    pub expression: String,
    /// What is wrong with it.
    pub reason: String,
}

impl fmt::Display for KeyPathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "invalid JMESPath expression {:?}: {}",
            self.expression, self.reason
        )
    }
}

impl std::error::Error for KeyPathError {}

/// A parsed JMESPath expression that picks part of an event.
///
/// Supported, which covers the Powertools docs and built-in envelopes:
///
/// - field paths: `body`, `requestContext.requestId`, `"quoted-key".id`
/// - array indexes: `Records[0].messageId`, and projections: `Records[*].messageId`
/// - multi-select lists and hashes: `[user_id, product_id]`, `{user: user_id, id: id}`
/// - pipes and the current node: `Records[0].Sns.Message | powertools_json(@)`
/// - Powertools' functions: `powertools_json(expr)` (parse a JSON string, such as an API
///   Gateway `body`), `powertools_base64(expr)` and `powertools_base64_gzip(expr)`
///
/// Anything else (filters, slices, other functions) is rejected when the expression is parsed.
///
/// ```
/// use powertools_common::KeyPath;
/// use serde_json::json;
///
/// let path = KeyPath::parse("Records[*].powertools_json(body).order_id").unwrap();
/// let event = json!({"Records": [{"body": "{\"order_id\": 1}"}, {"body": "{\"order_id\": 2}"}]});
/// assert_eq!(path.search(&event), json!([1, 2]));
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Function {
    Json,
    Base64,
    Base64Gzip,
}

#[derive(Debug, Clone, PartialEq)]
enum Expr {
    Current,
    Field(String),
    Index(i64),
    /// `left.right` or `left[index]`: evaluate `right` on the result of `left`.
    Sub(Box<Expr>, Box<Expr>),
    /// `left[*]right`: evaluate `right` on each element of `left`, dropping nulls.
    Projection(Box<Expr>, Box<Expr>),
    /// `left | right`: evaluate `right` on the whole result of `left`.
    Pipe(Box<Expr>, Box<Expr>),
    List(Vec<Expr>),
    Hash(Vec<(String, Expr)>),
    Call(Function, Box<Expr>),
}

impl KeyPath {
    /// Parses `source`.
    ///
    /// # Errors
    ///
    /// [`KeyPathError`] for syntax outside the supported subset.
    pub fn parse(source: &str) -> Result<Self, KeyPathError> {
        let mut parser = Parser {
            chars: source.chars().collect(),
            pos: 0,
        };
        let expr = parser
            .pipe()
            .and_then(|expr| {
                if parser.peek().is_none() {
                    Ok(expr)
                } else {
                    Err(format!("unexpected `{}`", parser.chars[parser.pos]))
                }
            })
            .map_err(|reason| KeyPathError {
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

fn call(function: Function, value: Value) -> Value {
    let Value::String(text) = value else {
        return Value::Null;
    };
    match function {
        Function::Json => serde_json::from_str(&text).unwrap_or(Value::Null),
        Function::Base64 => base64::engine::general_purpose::STANDARD
            .decode(text.trim())
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .map_or(Value::Null, Value::String),
        Function::Base64Gzip => base64::engine::general_purpose::STANDARD
            .decode(text.trim())
            .ok()
            .and_then(|bytes| {
                let mut out = String::new();
                flate2::read::GzDecoder::new(bytes.as_slice())
                    .read_to_string(&mut out)
                    .ok()
                    .map(|_| out)
            })
            .map_or(Value::Null, Value::String),
    }
}

fn eval(expr: &Expr, value: &Value) -> Value {
    match expr {
        Expr::Current => value.clone(),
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
        Expr::Sub(left, right) => {
            let left = eval(left, value);
            if left.is_null() {
                Value::Null
            } else {
                eval(right, &left)
            }
        }
        Expr::Projection(left, right) => match eval(left, value) {
            Value::Array(items) => Value::Array(
                items
                    .iter()
                    .map(|item| eval(right, item))
                    .filter(|v| !v.is_null())
                    .collect(),
            ),
            _ => Value::Null,
        },
        Expr::Pipe(left, right) => eval(right, &eval(left, value)),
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
        Expr::Call(function, inner) => call(*function, eval(inner, value)),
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

    fn peek_at(&self, offset: usize) -> Option<char> {
        let mut i = self.pos;
        let mut seen = 0;
        loop {
            while self.chars.get(i).is_some_and(|c| c.is_whitespace()) {
                i += 1;
            }
            if seen == offset {
                return self.chars.get(i).copied();
            }
            i += 1;
            seen += 1;
        }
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

    /// `pipe := chain ( "|" chain )*`
    fn pipe(&mut self) -> ParseResult<Expr> {
        let mut expr = self.expression()?;
        while self.eat('|') {
            let right = self.expression()?;
            expr = Expr::Pipe(Box::new(expr), Box::new(right));
        }
        Ok(expr)
    }

    fn expression(&mut self) -> ParseResult<Expr> {
        let primary = self.primary()?;
        self.chain(primary)
    }

    /// Steps after a primary: `.step`, `[n]` and `[*]` (which takes every later step).
    fn chain(&mut self, mut expr: Expr) -> ParseResult<Expr> {
        loop {
            if self.eat('.') {
                let step = self.step()?;
                expr = Expr::Sub(Box::new(expr), Box::new(step));
            } else if self.peek() == Some('[') && self.peek_at(1) == Some('*') {
                self.pos += 1;
                self.expect('*')?;
                self.expect(']')?;
                let right = self.chain(Expr::Current)?;
                return Ok(Expr::Projection(Box::new(expr), Box::new(right)));
            } else if self.peek() == Some('[') && self.is_index_ahead() {
                self.pos += 1;
                let index = self.number()?;
                self.expect(']')?;
                expr = Expr::Sub(Box::new(expr), Box::new(Expr::Index(index)));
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
            Some('@') => {
                self.pos += 1;
                Ok(Expr::Current)
            }
            Some('[') if self.peek_at(1) == Some('*') => Ok(Expr::Current),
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
        self.peek_at(1)
            .is_some_and(|c| c.is_ascii_digit() || c == '-')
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
        let mut items = vec![self.pipe()?];
        while self.eat(',') {
            items.push(self.pipe()?);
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
            entries.push((key, self.pipe()?));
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
                        let Some(escaped) = self.chars.get(self.pos + 1).copied() else {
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
                    "unexpected `{c}`; only fields, indexes, projections, multi-selects, pipes and powertools_* functions are supported"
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
            let function = match name.as_str() {
                "powertools_json" => Function::Json,
                "powertools_base64" => Function::Base64,
                "powertools_base64_gzip" => Function::Base64Gzip,
                other => {
                    return Err(format!(
                        "function `{other}` is not supported; only powertools_json, powertools_base64 and powertools_base64_gzip"
                    ));
                }
            };
            self.pos += 1;
            let inner = self.pipe()?;
            self.expect(')')?;
            return Ok(Expr::Call(function, Box::new(inner)));
        }
        Ok(Expr::Field(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write as _;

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
        assert_eq!(search("Records[*].messageId", &event), json!(["m1", "m2"]));
        assert_eq!(search("@.user_id", &event), json!("u"));
    }

    #[test]
    fn powertools_functions_and_pipes() {
        let event = json!({"body": "{\"order\": {\"id\": 5}}"});
        assert_eq!(search("powertools_json(body).order.id", &event), json!(5));
        assert_eq!(search("powertools_json(nope)", &event), Value::Null);

        let sns = json!({"Records": [{"Sns": {"Message": "{\"a\": 1}"}}]});
        assert_eq!(
            search("Records[0].Sns.Message | powertools_json(@)", &sns),
            json!({"a": 1})
        );

        let kinesis = json!({"Records": [{"kinesis": {"data": "eyJ0IjogMX0="}}]});
        assert_eq!(
            search(
                "Records[*].kinesis.powertools_json(powertools_base64(data))",
                &kinesis
            ),
            json!([{"t": 1}])
        );

        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(br#"{"logEvents": [{"message": "hi"}, {"message": "yo"}]}"#)
            .unwrap();
        let data = base64::engine::general_purpose::STANDARD.encode(gz.finish().unwrap());
        let logs = json!({"awslogs": {"data": data}});
        assert_eq!(
            search(
                "awslogs.powertools_base64_gzip(data) | powertools_json(@).logEvents[*]",
                &logs
            ),
            json!([{"message": "hi"}, {"message": "yo"}])
        );
    }

    #[test]
    fn unsupported_syntax_is_rejected() {
        for bad in ["a[?b == `1`]", "length(a)", "a[0:2]", "", "a.", "a ||| b"] {
            assert!(KeyPath::parse(bad).is_err(), "{bad} should be rejected");
        }
    }
}
