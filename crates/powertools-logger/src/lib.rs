//! Structured JSON logging for AWS Lambda functions written in Rust.
//!
//! The logger is a [`tracing_subscriber::Layer`]: you keep writing logs with the usual
//! `tracing` macros (`info!`, `warn!`, ...) and every event comes out as one JSON line
//! with the same keys as the Powertools for AWS Lambda (Python) logger:
//!
//! ```json
//! {"level":"INFO","location":"orders:12","message":"processing order","timestamp":"2026-12-23T04:30:00.123Z","service":"orders","cold_start":true,"function_name":"orders-fn","function_memory_size":128,"function_arn":"arn:aws:lambda:us-east-1:123456789012:function:orders-fn","function_request_id":"c6af9ac6-7b61-11e6-9a41-93e812345678","xray_trace_id":"1-5759e988-bd862e3fe1be46a994272793","order_id":"123"}
//! ```
//!
//! The invocation keys (`cold_start`, `function_request_id`, ...) come from the
//! [`PowertoolsLayer`](powertools_common::PowertoolsLayer) wrapped around your handler.
//!
//! # Configuration
//!
//! | Variable | Meaning | Default |
//! | --- | --- | --- |
//! | `POWERTOOLS_SERVICE_NAME` | Value of the `service` key | `service_undefined` |
//! | `POWERTOOLS_LOG_LEVEL` | Minimum level written; `AWS_LAMBDA_LOG_LEVEL` wins over it | `INFO` |
//!
//! Logs from the runtime, HTTP, TLS and AWS SDK crates ([`LIBRARY_TARGETS`]) stay at `WARN` even
//! when the function logs at `DEBUG`, so the function's own logs are not buried. Change it with
//! [`Logger::with_library_level`].
//!
//! # Example
//!
//! ```no_run
//! use lambda_runtime::{Error, LambdaEvent, tower::ServiceBuilder};
//! use powertools_common::PowertoolsLayer;
//! use powertools_logger::Logger;
//! use serde_json::Value;
//!
//! async fn handler(event: LambdaEvent<Value>) -> Result<Value, Error> {
//!     tracing::info!(order_id = "123", "processing order");
//!     Ok(event.payload)
//! }
//!
//! # async fn run() -> Result<(), Error> {
//! Logger::from_env().init()?;
//! let service = ServiceBuilder::new()
//!     .layer(PowertoolsLayer::new())
//!     .service_fn(handler);
//! lambda_runtime::run(service).await
//! # }
//! ```

mod clock;
mod json_layer;
mod level;
mod logger;
mod visitor;

pub use clock::{Clock, SystemClock};
pub use json_layer::{IGNORED_SPANS, PowertoolsJsonLayer, RESERVED_KEYS};
pub use level::parse_level;
pub use logger::{Logger, LoggerError};
pub use powertools_common::LIBRARY_TARGETS;
pub use tracing_subscriber::filter::LevelFilter;
