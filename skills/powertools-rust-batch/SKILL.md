---
name: powertools-rust-batch
description: Processes SQS, Kinesis Data Streams or DynamoDB Streams batches in an AWS Lambda function written in Rust with partial batch responses, using the powertools-lambda crate, so only failed records are retried. Use when the user asks about batch processing, partial failures, batchItemFailures, ReportBatchItemFailures, poison messages, FIFO ordering, or to match the Powertools batch utility from Python or TypeScript.
---

# Partial batch failures in a Rust Lambda

## 1. Event source mapping

Turn on `ReportBatchItemFailures` (SAM: `FunctionResponseTypes: [ReportBatchItemFailures]`,
CDK: `reportBatchItemFailures: true`). Without it Lambda ignores the response. For SQS, add a
dead-letter queue with a `maxReceiveCount` so a poison message stops coming back.

## 2. Dependencies

```toml
powertools-lambda = { version = "0.1", features = ["logger", "batch"] }   # or the git repo until published
```

## 3. Handler

```rust
use powertools_lambda::batch::{BatchProcessor, BatchResponse, SqsEvent, SqsRecord};

async fn process_record(record: SqsRecord) -> Result<(), lambda_runtime::Error> {
    let order: Order = record.json()?;     // a parse error fails only this record
    save(order).await
}

async fn handler(event: LambdaEvent<SqsEvent>) -> Result<BatchResponse, lambda_runtime::Error> {
    Ok(BatchProcessor::new().process(event.payload.records, process_record).await?)
}
```

- Kinesis: `KinesisEvent`, `record.json::<T>()` decodes base64. DynamoDB Streams:
  `DynamoDbEvent`, `record.dynamodb.new_image` in DynamoDB JSON.
- Each record must be safe to run twice; pair it with the idempotency utility when it charges,
  sends or writes something.
- `with_concurrency(n)` for independent SQS messages. Keep 1 for Kinesis and DynamoDB Streams
  when the order within a shard matters.

## 4. FIFO queues

Use `SqsFifoProcessor::new()`: after a failure the rest of the batch is reported as failed
without running, so order is kept. `skip_group_on_error(true)` holds back only the failed
message group.

## 5. Verify

- Tests: build an `SqsEvent` from JSON with one bad message; the response must list only its
  `messageId`. A batch where every record fails returns `BatchError::AllRecordsFailed`.
- In AWS: send good and bad messages; good ones are processed once and the bad ones end in the
  dead-letter queue after `maxReceiveCount` receives.
