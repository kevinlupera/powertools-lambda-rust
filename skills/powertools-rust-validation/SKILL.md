---
name: powertools-rust-validation
description: Validates incoming events and outgoing responses of an AWS Lambda function written in Rust against JSON Schema, with Powertools envelopes for API Gateway, SQS, SNS, EventBridge, Kinesis and CloudWatch Logs, using the powertools-lambda crate. Use when the user asks for input validation, JSON Schema, payload checks, contract checks between services, or to match the Powertools validator from Python or TypeScript.
---

# JSON Schema validation in a Rust Lambda

## 1. Dependencies and schemas

```toml
powertools-lambda = { version = "0.1", features = ["logger", "validation"] }   # or the git repo until published
```

Keep schemas as files next to the code (`schemas/order.json`) and load them with
`include_str!`, so they ship in the binary and can be shared with other services. Declare the
draft in `$schema`; draft-07 is the safe choice when other languages read the same file.

## 2. Pick the envelope

| Event | Envelope |
| --- | --- |
| API Gateway REST or HTTP, JSON body | `envelopes::API_GATEWAY_REST` / `API_GATEWAY_HTTP` |
| SQS (each message body) | `envelopes::SQS` |
| SNS message | `envelopes::SNS` |
| EventBridge `detail` | `envelopes::EVENTBRIDGE` |
| Kinesis (each record, base64) | `envelopes::KINESIS_DATA_STREAM` |
| CloudWatch Logs subscription | `envelopes::CLOUDWATCH_LOGS` |
| Anything else | a JMESPath string, such as `"detail.order"` |

## 3. Wire it

```rust
let inbound = Validator::new(Schema::from_json(include_str!("../schemas/order.json"))?)
    .with_envelope(envelopes::EVENTBRIDGE)?;
let service = ServiceBuilder::new()
    .layer(PowertoolsLayer::new())
    .layer(ValidationLayer::new().inbound(inbound))
    .service_fn(handler);
```

- Compile schemas once in `main`; compiling per invocation is slow.
- For API routes in the event handler, validate the body yourself and answer 400:
  `schema.validate_json(&request.body_text()).map_err(|e| ServiceError::bad_request(e.to_string()))?`.
  The layer fails the invocation instead, which API Gateway turns into a 502.
- For SQS batches, prefer validating each record inside the batch handler, so one bad message
  is reported as a failed item instead of failing the whole batch.

## 4. Verify

- Test a valid and an invalid sample against the schema; assert on `error.path` and
  `error.rule` (for example `["items", "1"]` and `required`).
- `outbound` checks the response too; use it when other services rely on the response shape.
