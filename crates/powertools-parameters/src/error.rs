use std::error::Error as StdError;

/// Why a parameter could not be read.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ParametersError {
    /// The source has no parameter with this name.
    #[error("parameter {name} not found")]
    NotFound {
        /// The name asked for.
        name: String,
    },
    /// The value could not be turned into the requested type.
    #[error("parameter {name} could not be transformed: {reason}")]
    Transform {
        /// The name asked for.
        name: String,
        /// What went wrong.
        reason: String,
    },
    /// This source cannot do what was asked, such as reading several values at once.
    #[error("{0}")]
    Unsupported(String),
    /// The source (AWS or other) failed.
    #[error("parameter source failed: {0}")]
    Source(#[source] Box<dyn StdError + Send + Sync>),
}
