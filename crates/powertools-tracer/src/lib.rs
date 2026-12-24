//! AWS X-Ray tracing for AWS Lambda functions written in Rust, with the behavior of the
//! Powertools for AWS Lambda tracer, built on `tracing` spans.
//!
//! - The invocation becomes a `## handler` subsegment with the `ColdStart` and `Service`
//!   annotations, and the handler's error (fault, cause and `handler error` metadata).
//! - Each `#[tracing::instrument]` span inside it becomes a `## <span name>` subsegment.
//! - Span fields named `annotation.<key>` become annotations and `metadata.<key>` become
//!   metadata; [`put_annotation`] and [`put_metadata`] add them from code.
//!
//! Subsegments are sent over UDP to the X-Ray daemon that Lambda runs when active tracing is
//! enabled on the function, the same way the X-Ray SDKs do. No collector or extension needed.
//!
//! # Configuration
//!
//! | Variable | Meaning | Default |
//! | --- | --- | --- |
//! | `POWERTOOLS_SERVICE_NAME` | `Service` annotation and metadata namespace | none |
//! | `POWERTOOLS_TRACE_DISABLED` | `true` turns tracing off | `false` |
//! | `POWERTOOLS_TRACER_CAPTURE_ERROR` | Record handler errors as metadata | `true` |
//!
//! Outside Lambda (no `AWS_LAMBDA_FUNCTION_NAME` or `AWS_XRAY_DAEMON_ADDRESS`) the tracer turns
//! itself off, like Powertools. Capturing the handler's response as metadata
//! (`POWERTOOLS_TRACER_CAPTURE_RESPONSE`) is not supported yet: use [`put_metadata`].
//!
//! # Example
//!
//! ```no_run
//! use lambda_runtime::{Error, LambdaEvent, tower::ServiceBuilder};
//! use powertools_common::PowertoolsLayer;
//! use powertools_tracer::{Tracer, put_annotation};
//! use serde_json::Value;
//! use tracing_subscriber::prelude::*;
//!
//! #[tracing::instrument(skip_all, fields(annotation.payment_id = %id))]
//! async fn charge(id: &str) {
//!     put_annotation("Gateway", "stripe");
//! }
//!
//! async fn handler(event: LambdaEvent<Value>) -> Result<Value, Error> {
//!     charge("ch_123").await;
//!     Ok(event.payload)
//! }
//!
//! # async fn run() -> Result<(), Error> {
//! let tracer = Tracer::from_env();
//! tracing_subscriber::registry().with(tracer.layer()).init();
//! let service = ServiceBuilder::new()
//!     .layer(PowertoolsLayer::new().with_hook(tracer))
//!     .service_fn(handler);
//! lambda_runtime::run(service).await
//! # }
//! ```

mod api;
mod emitter;
mod header;
mod ids;
mod layer;
mod tracer;

pub use api::{AnnotationValue, put_annotation, put_metadata};
pub use emitter::{DAEMON_HEADER, Emitter, MemoryEmitter, UdpEmitter};
pub use header::TraceContext;
pub use layer::{ANNOTATION_PREFIX, HANDLER_SUBSEGMENT, METADATA_PREFIX, XRayLayer};
pub use tracer::Tracer;
