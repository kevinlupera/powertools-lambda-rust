---
name: powertools-rust-new-function
description: Creates a new AWS Lambda function in Rust that already has Powertools structured logging, a typed event, sample events and a local run script. Use when the user wants to start, scaffold or bootstrap a new Rust Lambda, or asks for a Rust Lambda template with Powertools.
---

# New Rust Lambda with powertools-lambda

## 1. Scaffold

Run the bundled script from the directory where the function should live:

```sh
<this skill's folder>/scripts/new_function.sh <function-name>
```

- `<function-name>`: lowercase with dashes, e.g. `orders-api`.
- Set `POWERTOOLS_SOURCE` to choose where the crate comes from until it is published:
  a local path (`POWERTOOLS_SOURCE=/path/to/powertools-rust/crates/powertools-lambda`) or a git URL
  (`POWERTOOLS_SOURCE=git:https://github.com/kevinlupera/powertools-lambda-rust`). Without it the
  crates.io version `0.1` is used.

It creates:

```text
<function-name>/
  Cargo.toml       lambda_runtime, powertools-lambda, serde, tokio, tracing
  src/main.rs      typed Request/Response, Logger + PowertoolsLayer wired, one info log
  events.json      two sample events for local runs
  README.md        how to run, deploy and configure
  scripts/run-local.sh         runs every event in events.json against a fake Lambda Runtime API
  scripts/mock_runtime_api.py  the fake Runtime API (Python 3, standard library only)
```

## 2. Shape the handler

- Replace `Request` and `Response` with the real event types. For AWS service events use
  `aws_lambda_events` (e.g. `aws_lambda_events::sqs::SqsEvent`) instead of hand-written structs.
- Keep business logic in plain functions that are easy to unit test; the handler only maps
  input to output and logs.
- Follow the `powertools-rust-logging` skill for how to log.

## 3. Verify

```sh
cd <function-name>
cargo clippy -- -D warnings
cargo test
scripts/run-local.sh       # logs and responses for every event, no AWS account needed
```

Check that each log line is JSON, that `cold_start` is `true` only on the first event, and that
every response is what the caller expects. With cargo-lambda installed you can also use
`cargo lambda watch` and `cargo lambda invoke --data-ascii '<one event>'`.

## 4. Deploy

`cargo lambda build --release --arm64` then `cargo lambda deploy`, or point SAM/CDK at the
`bootstrap` binary in `target/lambda/<function-name>/`. Set `POWERTOOLS_SERVICE_NAME` and
`POWERTOOLS_LOG_LEVEL` on the function.
