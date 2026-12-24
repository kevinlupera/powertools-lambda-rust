//! Partial batch responses for AWS Lambda functions written in Rust that read SQS, Kinesis
//! Data Streams or DynamoDB Streams, with the behavior of the Powertools for AWS Lambda batch
//! utility.
//!
//! Without it, one bad record makes Lambda retry the whole batch, so good records run twice
//! and the bad one blocks the queue or shard. [`BatchProcessor`] runs a handler per record
//! and returns `{"batchItemFailures": [...]}` with only the records that failed.
//! [`SqsFifoProcessor`] keeps FIFO order by holding back the messages after a failure.
//!
//! The event source mapping needs `FunctionResponseTypes: ["ReportBatchItemFailures"]`.
//!
//! ```no_run
//! use lambda_runtime::{Error, LambdaEvent, service_fn};
//! use powertools_batch::{BatchProcessor, BatchResponse, SqsEvent, SqsRecord};
//!
//! async fn process_order(record: SqsRecord) -> Result<(), Error> {
//!     let order: serde_json::Value = record.json()?;
//!     // ... charge the order
//!     Ok(())
//! }
//!
//! async fn handler(event: LambdaEvent<SqsEvent>) -> Result<BatchResponse, Error> {
//!     Ok(BatchProcessor::new().process(event.payload.records, process_order).await?)
//! }
//!
//! # async fn run() -> Result<(), Error> {
//! lambda_runtime::run(service_fn(handler)).await
//! # }
//! ```

mod processor;
mod records;

pub use processor::{BatchError, BatchProcessor, SqsFifoProcessor};
pub use records::{
    BatchItemFailure, BatchRecord, BatchResponse, DynamoDbChange, DynamoDbEvent, DynamoDbRecord,
    KinesisData, KinesisEvent, KinesisRecord, SqsEvent, SqsRecord,
};
