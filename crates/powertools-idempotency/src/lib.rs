//! Idempotency for AWS Lambda functions written in Rust, compatible with Powertools for AWS
//! Lambda: a repeated request returns the stored response instead of running the handler again.
//!
//! - [`IdempotencyLayer`] makes a whole handler idempotent; [`Idempotency::run`] wraps one
//!   piece of work, such as one record of a batch.
//! - Records are stored in DynamoDB with the same table layout, key format (md5 of the payload
//!   as Python's `json.dumps(sort_keys=True)` writes it) and statuses as Powertools, so Python,
//!   TypeScript and Rust functions can share a table. Enable the `dynamodb` feature for
//!   `DynamoDbStore`; [`MemoryStore`] is for tests.
//! - [`IdempotencyConfig`]: `event_key_jmespath`, `payload_validation_jmespath`,
//!   `raise_on_no_idempotency_key`, `expires_after_seconds` and `key_prefix`, with the
//!   [`KeyPath`] subset of JMESPath.
//!
//! `POWERTOOLS_IDEMPOTENCY_DISABLED=true` turns it off, for local tests.
//!
//! Not supported yet: the local in-memory cache in front of the store, `response_hook`, and
//! JMESPath functions other than `powertools_json`.
#![cfg_attr(docsrs, feature(doc_cfg))]

mod config;
#[cfg(feature = "dynamodb")]
mod dynamodb;
mod error;
mod idempotency;
mod layer;
mod pyjson;
mod record;
mod store;

pub use config::IdempotencyConfig;
#[cfg(feature = "dynamodb")]
pub use dynamodb::{DynamoDbStore, DynamoDbStoreBuilder};
pub use error::{IdempotencyError, RunError};
pub use idempotency::{DEFAULT_HANDLER_NAME, Idempotency, hash_payload};
pub use layer::{IdempotencyLayer, IdempotencyService};
pub use powertools_common::{KeyPath, KeyPathError};
pub use pyjson::python_json;
pub use record::{DataRecord, Status};
pub use store::{MemoryStore, PersistenceStore, PutOutcome, StoreError};
