//! Parameters and secrets for AWS Lambda functions written in Rust, cached between invocations,
//! with the behavior of the Powertools for AWS Lambda parameters utility.
//!
//! A [`Provider`] wraps one source and keeps each value for `max_age` (5 seconds by default,
//! or `POWERTOOLS_PARAMETERS_MAX_AGE`), so a warm function does not call AWS on every
//! invocation. Sources, one feature each:
//!
//! | Feature | Source | `get(name)` reads |
//! | --- | --- | --- |
//! | `ssm` | `SsmStore` | an SSM parameter; `get_multiple(path)` reads a path |
//! | `secrets` | `SecretsStore` | a Secrets Manager secret string |
//! | `appconfig` | `AppConfigStore` | an AppConfig configuration profile |
//! | `dynamodb` | `DynamoDbStore` | the `value` of item `id = name`; `get_multiple` by `sk` |
//!
//! `get_json` parses the value as JSON; [`GetOptions`] sets `max_age`, `force_fetch`,
//! `decrypt` (SSM `SecureString`, or `POWERTOOLS_PARAMETERS_SSM_DECRYPT`) and `recursive`.
//! [`MemoryStore`] stands in for AWS in tests.
//!
//! ```no_run
//! # #[cfg(feature = "ssm")]
//! # async fn run() -> Result<(), powertools_parameters::ParametersError> {
//! use powertools_parameters::{Provider, SsmStore};
//!
//! // Once, outside the handler:
//! let ssm = Provider::new(SsmStore::from_env().await);
//! // In the handler:
//! let table = ssm.get("/orders/table-name").await?;
//! # Ok(())
//! # }
//! ```
//!
//! Not there yet: base64 and binary transforms, the module-level `get_parameter` helpers,
//! setting parameters and SSM `get_parameters` by name list.
#![cfg_attr(docsrs, feature(doc_cfg))]

mod aws;
mod error;
mod provider;

#[cfg(feature = "appconfig")]
pub use aws::AppConfigStore;
#[cfg(feature = "dynamodb")]
pub use aws::DynamoDbStore;
#[cfg(feature = "secrets")]
pub use aws::SecretsStore;
#[cfg(feature = "ssm")]
pub use aws::SsmStore;
pub use error::ParametersError;
pub use provider::{
    DEFAULT_MAX_AGE, FetchOptions, GetOptions, MemoryStore, ParameterStore, Provider,
};
