---
name: powertools-rust-tracer
description: Adds AWS X-Ray tracing to an AWS Lambda function written in Rust, using the powertools-lambda crate and tracing spans. Use when the user asks to add tracing, X-Ray, subsegments, annotations, a service map or cold start traces to a Rust Lambda, or to match the Powertools tracer from Python or TypeScript.
---

# AWS X-Ray tracing for a Rust Lambda with powertools-lambda

The tracer turns `tracing` spans into X-Ray subsegments and sends them over UDP to the X-Ray
daemon that Lambda runs when active tracing is on. No collector, extension or SDK call.

## 1. Turn on active tracing

The function needs `TracingConfig: Mode: Active` (SAM: `Tracing: Active`, CDK:
`tracing: lambda.Tracing.ACTIVE`) and the `xray:PutTraceSegments` and
`xray:PutTelemetryRecords` permissions (`AWSXRayDaemonWriteAccess`). Without it, Lambda sends no
trace header and the tracer stays off.

## 2. Dependencies

```toml
powertools-lambda = { version = "0.1", features = ["logger", "tracer"] }   # or { git = "https://github.com/kevinlupera/powertools-lambda-rust", ... } until published
tracing-subscriber = "0.3"
```

## 3. Wire it in `main`

```rust
use lambda_runtime::{Error, tower::ServiceBuilder};
use powertools_lambda::{PowertoolsLayer, logger::Logger, tracer::Tracer};
use tracing_subscriber::prelude::*;

#[tokio::main]
async fn main() -> Result<(), Error> {
    let tracer = Tracer::from_env();
    tracing_subscriber::registry()
        .with(Logger::from_env().into_layer())
        .with(tracer.layer())
        .try_init()?;
    let service = ServiceBuilder::new()
        .layer(PowertoolsLayer::new().with_hook(tracer))
        .service_fn(handler);
    lambda_runtime::run(service).await
}
```

- Both halves are needed: `tracer.layer()` builds the subsegments, `with_hook(tracer)` gives them
  the trace header and the handler's error.
- If the function already calls `Logger::from_env().init()`, replace it with the registry above:
  only one global subscriber can be installed.

## 4. Trace the work

```rust
use powertools_lambda::tracer::{put_annotation, put_metadata};

#[tracing::instrument(skip_all, fields(annotation.order_id = %order.id))]
async fn save_order(order: &Order) -> Result<(), Error> {
    put_annotation("Table", "orders");                      // indexed, searchable
    put_metadata("item_count", order.items.len());          // not indexed, any JSON
    Ok(())
}
```

- Each `#[tracing::instrument]` (level INFO or above) becomes `## <function name>`.
- Annotations: letters, digits and underscores in the key; text, number or bool values. Use them
  for things you will search by (ids, status). X-Ray keeps 50 per trace.
- Metadata goes under the service name. Do not put secrets or personal data in either.
- Always use `skip_all` or `skip(...)` for large or sensitive arguments.

## 5. Configure

| Variable | Effect |
| --- | --- |
| `POWERTOOLS_SERVICE_NAME` | `Service` annotation and metadata namespace |
| `POWERTOOLS_TRACE_DISABLED` | `true` turns tracing off |
| `POWERTOOLS_TRACER_CAPTURE_ERROR` | `false` keeps the error text out of metadata (it stays as the cause) |

## 6. Verify

- In tests, use `Tracer::from_lookup(..).with_emitter(MemoryEmitter::new())` and read
  `emitter.documents()`; set the subscriber with `tracing::subscriber::set_default`.
- In AWS, open the trace in CloudWatch → X-Ray traces: the function's segment should contain
  `## handler` and your subsegments, and `annotation.ColdStart = true` should find cold starts.
