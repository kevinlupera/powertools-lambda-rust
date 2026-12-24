//! CloudWatch custom metrics for AWS Lambda functions written in Rust, through the
//! [Embedded Metric Format](https://docs.aws.amazon.com/AmazonCloudWatch/latest/monitoring/CloudWatch_Embedded_Metric_Format_Specification.html)
//! (EMF), with the same behavior and output as the Powertools for AWS Lambda metrics utility.
//!
//! Metrics are buffered during the invocation and written to standard output as one JSON
//! document when it ends. CloudWatch Logs extracts the metrics asynchronously, so recording a
//! metric costs no API call.
//!
//! ```json
//! {"_aws":{"Timestamp":1798000200000,"CloudWatchMetrics":[{"Namespace":"ServerlessAirline","Dimensions":[["service"]],"Metrics":[{"Name":"SuccessfulBooking","Unit":"Count"}]}]},"service":"booking","SuccessfulBooking":[1.0]}
//! ```
//!
//! # Configuration
//!
//! | Variable | Meaning | Default |
//! | --- | --- | --- |
//! | `POWERTOOLS_METRICS_NAMESPACE` | CloudWatch namespace | required |
//! | `POWERTOOLS_SERVICE_NAME` | `service` dimension on every metric | none |
//! | `POWERTOOLS_METRICS_FUNCTION_NAME` | `function_name` dimension of the cold start metric | the function's name |
//! | `POWERTOOLS_METRICS_DISABLED` | `true` writes nothing | `false` |
//!
//! # Example
//!
//! ```no_run
//! use lambda_runtime::{Error, LambdaEvent, tower::ServiceBuilder};
//! use powertools_common::PowertoolsLayer;
//! use powertools_metrics::{Metrics, Unit};
//! use serde_json::Value;
//!
//! # async fn run() -> Result<(), Error> {
//! let metrics = Metrics::from_env()?.with_cold_start_metric(true);
//! let recorder = metrics.clone();
//! let service = ServiceBuilder::new()
//!     .layer(PowertoolsLayer::new().with_hook(metrics))
//!     .service_fn(move |event: LambdaEvent<Value>| {
//!         let metrics = recorder.clone();
//!         async move {
//!             metrics.add_metric("SuccessfulBooking", 1.0, Unit::Count)?;
//!             Ok::<_, Error>(event.payload)
//!         }
//!     });
//! lambda_runtime::run(service).await
//! # }
//! ```
//!
//! # Limits
//!
//! Following the EMF specification and Powertools: at most 100 metrics and 100 values per
//! metric in one document (more are flushed early into a new document), at most 30 dimensions
//! including `service`, names in printable ASCII.
//!
//! With `lambda_runtime::run_concurrent`, invocations that overlap share one buffer, so their
//! metrics can be written in the same document.

mod emf;
mod error;
mod metrics;
mod unit;

pub use error::MetricsError;
pub use metrics::{COLD_START_METRIC, MAX_DIMENSIONS, MAX_METRICS, MAX_VALUES_PER_METRIC, Metrics};
pub use unit::{Resolution, Unit};
