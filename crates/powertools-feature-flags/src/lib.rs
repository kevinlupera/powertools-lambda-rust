//! Feature flags for AWS Lambda functions written in Rust, with the schema and rules of the
//! Powertools for AWS Lambda feature flags utility, so one AppConfig document can drive Python,
//! TypeScript and Rust functions.
//!
//! - Static flags, and flags with rules: the first rule whose conditions all match wins.
//! - Every condition action: `EQUALS`, `NOT_EQUALS`, the four comparisons, `STARTSWITH`,
//!   `ENDSWITH`, `KEY_IN_VALUE`, `KEY_NOT_IN_VALUE`, `VALUE_IN_KEY`, `VALUE_NOT_IN_KEY`,
//!   `ANY_IN_VALUE`, `ALL_IN_VALUE`, `NONE_IN_VALUE`, `MODULO_RANGE` for percentage rollouts,
//!   and the schedule actions for times of day, date ranges and days of the week in any time
//!   zone.
//! - Non-boolean flags (`"boolean_type": false`) that return any JSON value.
//! - [`FeatureFlags::enabled_features`], envelopes, and the document checked against the
//!   schema before use.
//!
//! Flags come from a `powertools-parameters` [`Provider`](powertools_parameters::Provider), so
//! they are cached (5 seconds by default) and can come from AppConfig (feature `appconfig`),
//! SSM, a DynamoDB table or a custom store.
//!
//! ```no_run
//! # #[cfg(feature = "appconfig")]
//! # async fn run() {
//! use powertools_feature_flags::{AppConfigStore, FeatureFlags};
//! use powertools_parameters::Provider;
//! use serde_json::json;
//!
//! // Once, outside the handler: application = POWERTOOLS_SERVICE_NAME, environment "prod",
//! // configuration profile "features".
//! let flags = FeatureFlags::new(Provider::new(AppConfigStore::from_env("prod").await), "features");
//! // In the handler:
//! let context = json!({"tier": "premium", "user_id": 1234});
//! if flags.evaluate_bool("new_checkout", &context, false).await {
//!     // ...
//! }
//! # }
//! ```
#![cfg_attr(docsrs, feature(doc_cfg))]

mod error;
mod flags;
mod rules;
mod schema;

pub use error::FeatureFlagsError;
pub use flags::FeatureFlags;
#[cfg(feature = "appconfig")]
pub use powertools_parameters::AppConfigStore;
pub use rules::evaluate_feature;
pub use schema::{Action, Condition, Feature, Features, Rule};
