use std::error::Error as StdError;

/// Why an idempotent call could not run or return a stored result.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum IdempotencyError {
    /// Another invocation with the same key is running. Safe to retry later.
    #[error("an invocation with idempotency key {key} is already in progress")]
    AlreadyInProgress {
        /// The idempotency key.
        key: String,
    },
    /// A record exists for this key, but the fields picked by `payload_validation_jmespath`
    /// changed.
    #[error(
        "payload changed for idempotency key {key}: the fields under validation do not match the stored record"
    )]
    Validation {
        /// The idempotency key.
        key: String,
    },
    /// The key expression found nothing and `raise_on_no_idempotency_key` is on.
    #[error("no idempotency key found with expression {expression}")]
    KeyNotFound {
        /// The expression used.
        expression: String,
    },
    /// The record kept changing while we read it; retrying did not help.
    #[error("idempotency record {key} is in an inconsistent state")]
    InconsistentState {
        /// The idempotency key.
        key: String,
    },
    /// A key or validation expression is outside the supported JMESPath subset.
    #[error("invalid JMESPath expression {expression:?}: {reason}")]
    InvalidExpression {
        /// The expression.
        expression: String,
        /// What is wrong with it.
        reason: String,
    },
    /// The payload or the response could not be turned into JSON, or a stored response could
    /// not be read back as the handler's response type.
    #[error("idempotency serialization failed: {0}")]
    Serialization(String),
    /// The persistence store failed.
    #[error("idempotency persistence store failed: {0}")]
    Persistence(#[source] Box<dyn StdError + Send + Sync>),
}

/// What [`Idempotency::run`](crate::Idempotency::run) returns when it does not return the
/// handler's value.
#[derive(Debug, thiserror::Error)]
pub enum RunError<E> {
    /// The handler ran and failed. Its record was deleted so a retry runs it again.
    #[error("{0}")]
    Handler(E),
    /// The idempotency machinery stopped the call.
    #[error(transparent)]
    Idempotency(#[from] IdempotencyError),
}

impl From<powertools_common::KeyPathError> for IdempotencyError {
    fn from(error: powertools_common::KeyPathError) -> Self {
        Self::InvalidExpression {
            expression: error.expression,
            reason: error.reason,
        }
    }
}
