//! Community Powertools for AWS Lambda in Rust.
//!
//! This is an independent, community project inspired by
//! [Powertools for AWS Lambda](https://docs.aws.amazon.com/powertools/). It is not
//! maintained or endorsed by AWS.
//!
//! Each utility lives behind a cargo feature, so a function only compiles what it uses:
//!
//! | Feature | Utility | Status |
//! | --- | --- | --- |
//! | `logger` (default) | [`logger`]: structured JSON logs | available |
//! | `metrics` | [`metrics`]: CloudWatch Embedded Metric Format | available |
//! | `tracer` | [`tracer`]: AWS X-Ray subsegments from `tracing` spans | available |
//! | `idempotency` | [`idempotency`]: run a handler once per request (`idempotency-dynamodb` for DynamoDB) | available |
//! | `event-handler` | [`event_handler`]: REST routes for API Gateway, ALB and Function URLs | available |
//! | `parameters` | [`parameters`]: cached values from SSM, Secrets Manager, AppConfig, DynamoDB | available |
//! | `batch` | [`batch`]: partial batch responses for SQS, Kinesis and DynamoDB Streams | available |
//! | `validation` | [`validation`]: JSON Schema validation of events and responses | available |
//! | `feature-flags` | [`feature_flags`]: rule-based feature flags from AppConfig | available |
//! | `data-masking` | [`data_masking`]: erase fields, encrypt with KMS (`data-masking-kms`) | available |
//! | `streaming` | [`streaming`]: read large S3 objects with gzip, CSV and zip (`streaming-s3`) | available |
//!
//! ```no_run
//! use lambda_runtime::{Error, LambdaEvent, tower::ServiceBuilder};
//! use powertools_lambda::{logger::Logger, PowertoolsLayer};
//! use serde_json::Value;
//!
//! async fn handler(event: LambdaEvent<Value>) -> Result<Value, Error> {
//!     tracing::info!(order_id = "123", "processing order");
//!     Ok(event.payload)
//! }
//!
//! #[tokio::main]
//! async fn main() -> Result<(), Error> {
//!     Logger::from_env().init()?;
//!     let service = ServiceBuilder::new()
//!         .layer(PowertoolsLayer::new())
//!         .service_fn(handler);
//!     lambda_runtime::run(service).await
//! }
//! ```
#![cfg_attr(docsrs, feature(doc_cfg))]

pub use powertools_common::{
    ColdStart, Invocation, InvocationHook, KeyPath, KeyPathError, PowertoolsLayer, ServiceConfig,
};

/// Structured JSON logging. Enabled by the `logger` feature.
#[cfg(feature = "logger")]
pub mod logger {
    pub use powertools_logger::*;
}

/// CloudWatch custom metrics in Embedded Metric Format. Enabled by the `metrics` feature.
#[cfg(feature = "metrics")]
pub mod metrics {
    pub use powertools_metrics::*;
}

/// AWS X-Ray tracing from `tracing` spans. Enabled by the `tracer` feature.
#[cfg(feature = "tracer")]
pub mod tracer {
    pub use powertools_tracer::*;
}

/// Idempotent handlers backed by DynamoDB. Enabled by the `idempotency` feature; the
/// DynamoDB store needs `idempotency-dynamodb`.
#[cfg(feature = "idempotency")]
pub mod idempotency {
    pub use powertools_idempotency::*;
}

/// REST routing for API Gateway REST and HTTP APIs, ALB and Function URLs. Enabled by the
/// `event-handler` feature.
#[cfg(feature = "event-handler")]
pub mod event_handler {
    pub use powertools_event_handler::*;
}

/// Cached parameters and secrets from SSM, Secrets Manager, AppConfig and DynamoDB. Enabled by
/// the `parameters` feature plus one `parameters-<provider>` feature per source.
#[cfg(feature = "parameters")]
pub mod parameters {
    pub use powertools_parameters::*;
}

/// Partial batch responses for SQS, Kinesis and DynamoDB Streams. Enabled by the `batch`
/// feature.
#[cfg(feature = "batch")]
pub mod batch {
    pub use powertools_batch::*;
}

/// JSON Schema validation of events and responses, with envelopes. Enabled by the `validation`
/// feature.
#[cfg(feature = "validation")]
pub mod validation {
    pub use powertools_validation::*;
}

/// Feature flags with rules, from AppConfig or any parameter store. Enabled by the
/// `feature-flags` feature (`feature-flags-appconfig` for AppConfig).
#[cfg(feature = "feature-flags")]
pub mod feature_flags {
    pub use powertools_feature_flags::*;
}

/// Erase and encrypt sensitive fields. Enabled by the `data-masking` feature
/// (`data-masking-kms` for KMS encryption).
#[cfg(feature = "data-masking")]
pub mod data_masking {
    pub use powertools_data_masking::*;
}

/// Read large S3 objects as streams, with gzip, CSV and zip. Enabled by the `streaming`
/// feature (`streaming-s3` for S3).
#[cfg(feature = "streaming")]
pub mod streaming {
    pub use powertools_streaming::*;
}
