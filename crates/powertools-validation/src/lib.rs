//! JSON Schema validation for AWS Lambda functions written in Rust, with the behavior of the
//! Powertools for AWS Lambda validation utility.
//!
//! - [`Schema`] compiles a JSON Schema once; [`Schema::validate`] returns a
//!   [`SchemaValidationError`] with the message, path and failing rule.
//! - [`Validator`] adds an envelope that unwraps the payload first, with the same expressions
//!   as Powertools ([`envelopes`]: API Gateway, SQS, SNS, `EventBridge`, Kinesis, `CloudWatch`
//!   Logs) or your own `JMESPath`.
//! - [`ValidationLayer`] checks every event before the handler, and its response after.
//!
//! ```
//! use powertools_validation::{Schema, Validator, envelopes};
//! use serde_json::json;
//!
//! let schema = Schema::new(&json!({
//!     "type": "object",
//!     "required": ["user_id", "amount"],
//!     "properties": {"amount": {"type": "number", "exclusiveMinimum": 0}}
//! }))?;
//! let validator = Validator::new(schema).with_envelope(envelopes::API_GATEWAY_REST)?;
//! let event = json!({"body": "{\"user_id\": \"u1\", \"amount\": -5}"});
//! let error = validator.validate(&event).unwrap_err();
//! assert!(error.to_string().contains("amount"));
//! # Ok::<(), powertools_validation::ValidationError>(())
//! ```

mod error;
mod layer;
mod schema;

pub use error::{SchemaValidationError, ValidationError};
pub use layer::{ValidationLayer, ValidationService};
pub use schema::{Schema, Validator, envelopes};
