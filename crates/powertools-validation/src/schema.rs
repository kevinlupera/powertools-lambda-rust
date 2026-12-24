use std::fmt;
use std::sync::Arc;

use powertools_common::KeyPath;
use serde_json::Value;

use crate::error::{SchemaValidationError, ValidationError};

/// Envelopes that unwrap the payload from common event sources, the same expressions as
/// Powertools' `envelopes` module. Use them with [`Validator::with_envelope`].
pub mod envelopes {
    /// The JSON body of an API Gateway REST API request.
    pub const API_GATEWAY_REST: &str = "powertools_json(body)";
    /// The JSON body of an API Gateway HTTP API request.
    pub const API_GATEWAY_HTTP: &str = "powertools_json(body)";
    /// The JSON body of every SQS message.
    pub const SQS: &str = "Records[*].powertools_json(body)";
    /// The JSON message of the first SNS record.
    pub const SNS: &str = "Records[0].Sns.Message | powertools_json(@)";
    /// The `detail` of an `EventBridge` event.
    pub const EVENTBRIDGE: &str = "detail";
    /// The `detail` of a `CloudWatch` Events scheduled event.
    pub const CLOUDWATCH_EVENTS_SCHEDULED: &str = "detail";
    /// The JSON data of every Kinesis record, base64-decoded.
    pub const KINESIS_DATA_STREAM: &str =
        "Records[*].kinesis.powertools_json(powertools_base64(data))";
    /// Every log event of a `CloudWatch` Logs subscription, decoded and decompressed.
    pub const CLOUDWATCH_LOGS: &str =
        "awslogs.powertools_base64_gzip(data) | powertools_json(@).logEvents[*]";
}

/// A compiled JSON Schema. Compile it once, outside the handler.
///
/// ```
/// use powertools_validation::Schema;
/// use serde_json::json;
///
/// let schema = Schema::new(&json!({
///     "type": "object",
///     "required": ["order_id"],
///     "properties": {"order_id": {"type": "string"}}
/// }))?;
/// assert!(schema.validate(&json!({"order_id": "o-1"})).is_ok());
/// assert!(schema.validate(&json!({"order_id": 7})).is_err());
/// # Ok::<(), powertools_validation::ValidationError>(())
/// ```
#[derive(Clone)]
pub struct Schema {
    validator: Arc<jsonschema::Validator>,
}

impl fmt::Debug for Schema {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Schema").finish_non_exhaustive()
    }
}

fn path_segments(pointer: &str) -> Vec<String> {
    pointer
        .split('/')
        .skip(1)
        .map(|s| s.replace("~1", "/").replace("~0", "~"))
        .collect()
}

impl Schema {
    /// Compiles `schema` (any JSON Schema draft that declares `$schema`, 2020-12 otherwise).
    ///
    /// # Errors
    ///
    /// [`ValidationError::InvalidSchema`] when `schema` is not a valid JSON Schema.
    pub fn new(schema: &Value) -> Result<Self, ValidationError> {
        let validator = jsonschema::validator_for(schema)
            .map_err(|error| ValidationError::InvalidSchema(error.to_string()))?;
        Ok(Self {
            validator: Arc::new(validator),
        })
    }

    /// Compiles a schema written as JSON text, such as one from `include_str!`.
    ///
    /// # Errors
    ///
    /// [`ValidationError::InvalidSchema`] when the text is not JSON or not a valid schema.
    pub fn from_json(text: &str) -> Result<Self, ValidationError> {
        let schema: Value = serde_json::from_str(text)
            .map_err(|error| ValidationError::InvalidSchema(error.to_string()))?;
        Self::new(&schema)
    }

    /// Checks `value` against the schema.
    ///
    /// # Errors
    ///
    /// [`SchemaValidationError`] with the first problem and the list of all of them.
    pub fn validate(&self, value: &Value) -> Result<(), Box<SchemaValidationError>> {
        let mut errors = self.validator.iter_errors(value).peekable();
        let Some(first) = errors.peek() else {
            return Ok(());
        };
        let path = path_segments(first.instance_path().as_str());
        let rule = path_segments(first.schema_path().as_str())
            .pop()
            .unwrap_or_default();
        let message = first.to_string();
        let failed = first.instance().clone().into_owned();
        let all = errors
            .map(|error| {
                let at = error.instance_path().as_str().to_string();
                if at.is_empty() {
                    error.to_string()
                } else {
                    format!("{at}: {error}")
                }
            })
            .collect();
        Err(Box::new(SchemaValidationError {
            message,
            path,
            rule,
            value: failed,
            errors: all,
        }))
    }

    /// Parses `text` as JSON and checks it, for request bodies.
    ///
    /// # Errors
    ///
    /// [`ValidationError::Serialization`] when `text` is not JSON, or
    /// [`ValidationError::Schema`].
    pub fn validate_json(&self, text: &str) -> Result<Value, ValidationError> {
        let value: Value = serde_json::from_str(text)
            .map_err(|error| ValidationError::Serialization(error.to_string()))?;
        self.validate(&value)?;
        Ok(value)
    }
}

/// A schema plus an optional envelope that picks the part of the event to check, like
/// Powertools' `validate(event, schema, envelope)`.
///
/// When the envelope projects a list (`Records[*]...`, as [`envelopes::SQS`] and
/// [`envelopes::KINESIS_DATA_STREAM`] do), each item is checked against the schema, and the
/// error path starts with the item's position.
///
/// ```
/// use powertools_validation::{Schema, Validator, envelopes};
/// use serde_json::json;
///
/// let order = Schema::new(&json!({"type": "object", "required": ["order_id"]}))?;
/// let validator = Validator::new(order).with_envelope(envelopes::SQS)?;
/// let event = json!({"Records": [{"body": "{\"order_id\": \"o-1\"}"}]});
/// let orders = validator.validate(&event)?;
/// assert_eq!(orders, json!([{"order_id": "o-1"}]));
/// # Ok::<(), powertools_validation::ValidationError>(())
/// ```
#[derive(Debug, Clone)]
pub struct Validator {
    schema: Schema,
    envelope: Option<KeyPath>,
}

impl Validator {
    /// Checks the whole value against `schema`.
    #[must_use]
    pub fn new(schema: Schema) -> Self {
        Self {
            schema,
            envelope: None,
        }
    }

    /// Checks only the part `envelope` picks, such as [`envelopes::EVENTBRIDGE`].
    ///
    /// # Errors
    ///
    /// [`ValidationError::InvalidEnvelope`] for an unsupported expression.
    pub fn with_envelope(mut self, envelope: &str) -> Result<Self, ValidationError> {
        self.envelope = Some(KeyPath::parse(envelope)?);
        Ok(self)
    }

    /// Unwraps `event` with the envelope, checks it, and returns what was checked.
    ///
    /// # Errors
    ///
    /// [`ValidationError::Schema`] when it does not match.
    pub fn validate(&self, event: &Value) -> Result<Value, ValidationError> {
        let Some(envelope) = &self.envelope else {
            self.schema.validate(event)?;
            return Ok(event.clone());
        };
        let data = envelope.search(event);
        let projects = envelope.to_string().contains("[*]");
        match &data {
            Value::Array(items) if projects => {
                for (index, item) in items.iter().enumerate() {
                    self.schema.validate(item).map_err(|mut error| {
                        error.path.insert(0, index.to_string());
                        error
                    })?;
                }
            }
            _ => self.schema.validate(&data)?,
        }
        Ok(data)
    }
}
