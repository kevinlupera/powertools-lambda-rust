---
name: powertools-rust-logging
description: Adds Powertools-style structured JSON logging to an AWS Lambda function written in Rust, using the powertools-lambda crate. Use when the user asks to add logging, structured logs, Powertools, cold start or request id logging to a Rust Lambda, or to make Rust Lambda logs look like Powertools Python or TypeScript logs.
---

# Structured logging for a Rust Lambda with powertools-lambda

Goal: every log line is one JSON object with the Powertools keys (`level`, `location`,
`message`, `timestamp`, `service`, `cold_start`, `function_name`, `function_memory_size`,
`function_arn`, `function_request_id`, `xray_trace_id`) plus the fields the code adds.

## 1. Look before changing

- Find the function's `Cargo.toml` and `main.rs`. Confirm it uses `lambda_runtime` (or
  `lambda_http`, see step 5).
- Find any existing logging setup: `tracing_subscriber::fmt()...init()`,
  `lambda_runtime::tracing::init_default_subscriber()`, `env_logger`, `println!`. Only one
  global subscriber can exist, so the old setup must be removed, not kept beside the new one.

## 2. Dependencies

```toml
[dependencies]
powertools-lambda = "0.1"          # until it is on crates.io: { git = "https://github.com/kevinlupera/powertools-lambda-rust" } or { path = "<path>" }
lambda_runtime = "1.5"
tracing = "0.1"
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

## 3. Wire it in `main`

```rust
use lambda_runtime::{Error, LambdaEvent, tower::ServiceBuilder};
use powertools_lambda::{PowertoolsLayer, logger::Logger};

#[tokio::main]
async fn main() -> Result<(), Error> {
    Logger::from_env().init()?;
    let service = ServiceBuilder::new()
        .layer(PowertoolsLayer::new())
        .service_fn(handler);
    lambda_runtime::run(service).await
}
```

`Logger::init` must run once, before the runtime starts. `PowertoolsLayer` is what adds the
invocation keys and `cold_start`; without it lines only have the core keys.

## 4. Log with fields, not formatted strings

```rust
tracing::info!(order_id = %order.id, items = order.items, "processing order");
tracing::warn!(order_id = %order.id, "empty order rejected");
tracing::error!(error = %err, "payment failed");
```

- Put data in fields (`key = value`, `%` for Display, `?` for Debug). They become JSON keys
  that CloudWatch Logs Insights can query.
- Never log secrets, tokens or full payloads with personal data.
- Fields named `level`, `location`, `message`, `timestamp` or `service` are ignored on purpose.
- For context shared by several lines, open a span:
  `let _guard = tracing::info_span!("checkout", cart_id = %id).entered();`

## 5. Other runtimes

- `lambda_http`: same `Logger::init`; wrap the handler service with `PowertoolsLayer` the same way
  if the service takes `LambdaEvent`, otherwise log the request id manually from the request context.
- Concurrent mode (`run_concurrent`) works the same; `cold_start` is per execution environment.

## 6. Configure

| Variable | Effect | Default |
| --- | --- | --- |
| `POWERTOOLS_SERVICE_NAME` | `service` key | `service_undefined` |
| `POWERTOOLS_LOG_LEVEL` | Minimum level; `AWS_LAMBDA_LOG_LEVEL` wins over it | `INFO` |

Set them in the function's infrastructure code (SAM, CDK, Terraform, Serverless), not in code.

## 7. Verify

- `cargo build` and `cargo clippy -- -D warnings` pass.
- Run locally (`cargo lambda watch` + `cargo lambda invoke`) and check that each stdout line is
  valid JSON with `cold_start: true` on the first call and `false` after.
- In CloudWatch, this Logs Insights query should return rows:
  `fields @timestamp, level, message, function_request_id | filter service = "<service>"`
