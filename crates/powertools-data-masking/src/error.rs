use thiserror::Error;

/// Why data masking failed. The variants follow the exceptions of Powertools for Python.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum DataMaskingError {
    /// A field expression matched nothing and `raise_on_missing_field` is on (the default).
    #[error("Field or expression {expression} not found")]
    FieldNotFound {
        /// The expression as given.
        expression: String,
    },
    /// A field expression is outside the supported JSONPath subset.
    #[error("invalid field expression {expression}: {reason}")]
    InvalidExpression {
        /// The expression as given.
        expression: String,
        /// What is wrong with it.
        reason: String,
    },
    /// A masking rule's regular expression does not compile.
    #[error("Invalid regex pattern: {0}")]
    InvalidRegex(String),
    /// Fields can only be picked inside a JSON object or list.
    #[error("Unsupported data type. Expected a traversable type (object or list), but got {0}")]
    UnsupportedType(String),
    /// The data could not be turned into JSON, or the decrypted text is not JSON.
    #[error("data masking serialization failed: {0}")]
    Serialization(String),
    /// The provider could not encrypt with the configured keys.
    #[error("Failed to encrypt data: {0}")]
    EncryptKey(String),
    /// The provider could not decrypt the data key with the configured keys.
    #[error("Failed to decrypt data: {0}")]
    DecryptKey(String),
    /// The text is not something this provider encrypted.
    #[error(
        "Data decryption failed. Please ensure that you are attempting to decrypt data that was previously encrypted: {0}"
    )]
    DecryptValue(String),
    /// The encryption context given to decrypt differs from the one used to encrypt.
    #[error(
        "Encryption context does not match. You must use the exact same context used during encryption"
    )]
    ContextMismatch,
}
