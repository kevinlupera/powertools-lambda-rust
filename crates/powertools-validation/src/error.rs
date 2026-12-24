use serde_json::Value;

/// A value that does not match its schema, like Powertools' `SchemaValidationError`.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("Failed schema validation. Error: {message}, Path: {path:?}")]
pub struct SchemaValidationError {
    /// The first problem, in words.
    pub message: String,
    /// Where it is in the value: `["data", "items", "0", "price"]`.
    pub path: Vec<String>,
    /// The schema keyword that failed, such as `required` or `type`.
    pub rule: String,
    /// The part of the value that failed.
    pub value: Value,
    /// Every problem found, in words, with its path.
    pub errors: Vec<String>,
}

/// Why validation did not pass.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ValidationError {
    /// The value does not match the schema.
    #[error(transparent)]
    Schema(#[from] Box<SchemaValidationError>),
    /// The schema itself is not a valid JSON Schema, like `InvalidSchemaFormatError`.
    #[error("invalid JSON Schema: {0}")]
    InvalidSchema(String),
    /// The envelope expression is outside the supported JMESPath subset, like
    /// `InvalidEnvelopeExpressionError`.
    #[error(transparent)]
    InvalidEnvelope(#[from] powertools_common::KeyPathError),
    /// The event or the response could not be turned into JSON.
    #[error("could not serialize the value to validate: {0}")]
    Serialization(String),
}
