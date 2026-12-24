---
name: powertools-rust-idempotency
description: Makes an AWS Lambda function written in Rust idempotent with DynamoDB, using the powertools-lambda crate, so retries and duplicate events return the stored response instead of running twice. Use when the user asks for idempotency, exactly-once processing, deduplicating retries, avoiding double charges, or to match the Powertools idempotency utility from Python or TypeScript.
---

# Idempotent Rust Lambda with powertools-lambda

## 1. Table and permissions

- DynamoDB table with a string partition key `id`, TTL turned on for `expiration`, on-demand
  billing. A table already used by Powertools for Python or TypeScript works as is.
- The function needs `dynamodb:PutItem`, `GetItem`, `UpdateItem` and `DeleteItem` on it.
- Pass the table name in an environment variable, for example `IDEMPOTENCY_TABLE_NAME`.

## 2. Dependencies

```toml
powertools-lambda = { version = "0.1", features = ["logger", "idempotency-dynamodb"] }   # or the git repo until published
```

The AWS SDK it uses needs Rust 1.94 or newer. Cross-compiling to musl needs a musl C compiler
(`cargo lambda build` handles it with zig).

## 3. Choose the key

Ask what makes two requests "the same" and pick only those fields: an order id, a payment id,
an SQS `messageId`. Never use timestamps or request ids that change on retry.

| Event | `with_event_key_jmespath` |
| --- | --- |
| API Gateway with JSON body | `powertools_json(body).order_id` |
| Several fields | `[user_id, product_id]` |
| Direct invoke | `order_id` |

Add `with_payload_validation_jmespath("amount")` for fields that must not change between
retries (a different amount with the same order id is then an error, not a replay).

## 4. Wire it

```rust
use powertools_lambda::idempotency::{DynamoDbStore, Idempotency, IdempotencyConfig, IdempotencyLayer};

let config = IdempotencyConfig::new()
    .with_event_key_jmespath("powertools_json(body).order_id")?
    .with_payload_validation_jmespath("powertools_json(body).amount")?;
let table = std::env::var("IDEMPOTENCY_TABLE_NAME")?;
let idempotency = Idempotency::new(DynamoDbStore::from_env(table).await).with_config(config);
let service = ServiceBuilder::new()
    .layer(PowertoolsLayer::new())
    .layer(IdempotencyLayer::new(idempotency))
    .service_fn(handler);
```

- The handler's response must implement `Serialize` and `Deserialize`; it is stored as JSON.
- For batches, wrap each record instead:
  `idempotency.clone().with_handler_name("process_record").run(&serde_json::to_value(&record)?, Some(ctx.deadline), || process(record)).await`.

## 5. Behavior to explain to the user

- Repeat within the expiry window (one hour by default): stored response, handler not run.
- Duplicate while the first still runs: `IdempotencyError::AlreadyInProgress`, safe to retry.
- Handler error: record deleted, the next retry runs it again.
- Event without the key: runs without idempotency and logs a warning, unless
  `with_raise_on_no_idempotency_key(true)`.

## 6. Verify

- Tests: `Idempotency::from_lookup(MemoryStore::new(), ...)` and call the service twice; the
  handler must run once.
- Locally against an emulator: set `AWS_ENDPOINT_URL` (Floci, DynamoDB Local) and invoke twice;
  the table should hold one `COMPLETED` item whose `data` is the response.
