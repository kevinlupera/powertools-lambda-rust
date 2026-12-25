use thiserror::Error;

/// Why reading a stream failed.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum StreamingError {
    /// S3 refused the request, such as a missing object or no permission.
    #[error("S3 request failed: {0}")]
    S3(String),
    /// Reading or seeking failed.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// The data is not a valid zip file, or the entry does not exist.
    #[error("zip: {0}")]
    Zip(String),
}
