/// Why feature flags could not be read.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FeatureFlagsError {
    /// The document breaks the Powertools feature flags schema.
    #[error("invalid feature flags schema in {feature}: {reason}")]
    Schema {
        /// The feature with the problem.
        feature: String,
        /// What is wrong.
        reason: String,
    },
    /// The store could not be read, like Powertools' `ConfigurationStoreError`.
    #[error("feature flags store failed: {0}")]
    Store(#[from] powertools_parameters::ParametersError),
    /// The envelope is outside the supported JMESPath subset.
    #[error(transparent)]
    InvalidEnvelope(#[from] powertools_common::KeyPathError),
}
