---
name: powertools-rust-metrics
description: Adds CloudWatch custom metrics in Embedded Metric Format to an AWS Lambda function written in Rust, using the powertools-lambda crate. Use when the user asks to add metrics, business metrics, EMF, a cold start metric or CloudWatch dashboards data to a Rust Lambda, or to match Powertools metrics from Python or TypeScript.
---

# CloudWatch metrics for a Rust Lambda with powertools-lambda

Metrics are buffered during the invocation and written to stdout as one EMF JSON line when it
ends. CloudWatch Logs extracts them; there is no `PutMetricData` call and no added latency.

## 1. Dependencies

```toml
powertools-lambda = { version = "0.1", features = ["logger", "metrics"] }   # or { git = "https://github.com/kevinlupera/powertools-lambda-rust", ... } until published
```

## 2. Wire it in `main`

```rust
use lambda_runtime::{Error, LambdaEvent, tower::ServiceBuilder};
use powertools_lambda::{PowertoolsLayer, logger::Logger, metrics::{Metrics, Unit}};

#[tokio::main]
async fn main() -> Result<(), Error> {
    Logger::from_env().init()?;
    let metrics = Metrics::from_env()?.with_cold_start_metric(true);
    let recorder = metrics.clone();
    let service = ServiceBuilder::new()
        .layer(PowertoolsLayer::new().with_hook(metrics))
        .service_fn(move |event| handler(recorder.clone(), event));
    lambda_runtime::run(service).await
}
```

- Create `Metrics` once. `with_hook` makes `PowertoolsLayer` flush it after every invocation,
  even when the handler returns an error. Without the hook, call `metrics.flush()` yourself.
- Pass a clone to the handler; clones share one buffer.

## 3. Record

```rust
metrics.add_metric("SuccessfulBooking", 1.0, Unit::Count)?;
metrics.add_dimension("environment", "prod")?;     // this invocation only
metrics.set_default_dimension("region", "eu")?;    // every invocation
metrics.add_metadata("booking_id", booking_id);    // searchable in logs, not a dimension
```

- Choose dimensions with low cardinality (environment, channel). Put ids in metadata: each distinct
  dimension value creates a new CloudWatch metric and costs money.
- High resolution: `add_metric_with_resolution(name, value, unit, Resolution::High)` (costs more).
- A metric with its own dimensions, written immediately: `single_metric(name, value, unit, &[("k", "v")])`.

## 4. Configure

| Variable | Effect |
| --- | --- |
| `POWERTOOLS_METRICS_NAMESPACE` | Namespace (required, `Metrics::from_env` errors without it) |
| `POWERTOOLS_SERVICE_NAME` | `service` dimension on every metric |
| `POWERTOOLS_METRICS_FUNCTION_NAME` | `function_name` dimension of `ColdStart` |
| `POWERTOOLS_METRICS_DISABLED` | `true` turns output off (tests, local runs) |

## 5. Verify

- Run the function locally and check that each invocation writes one line starting with `{"_aws"`.
- Every metric name in `_aws.CloudWatchMetrics[0].Metrics` must appear as a root key with an array
  of numbers, and every dimension name as a root key with a string.
- In AWS, metrics show under CloudWatch → Metrics → your namespace a minute or two after the
  invocation.
