//! Example Lambda function that reads orders from SQS and reports only the bad messages back,
//! so the good ones are not processed twice.
//!
//! The event source mapping needs `FunctionResponseTypes: ["ReportBatchItemFailures"]`. Run it
//! locally with `scripts/run-example.sh orders-batch`.

use lambda_runtime::{Error, LambdaEvent, tower::ServiceBuilder};
use powertools_lambda::PowertoolsLayer;
use powertools_lambda::batch::{BatchProcessor, BatchResponse, SqsEvent, SqsRecord};
use powertools_lambda::logger::Logger;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct Order {
    order_id: String,
    amount: f64,
}

/// Runs once per message. An error marks only this message for retry.
async fn process_order(record: SqsRecord) -> Result<(), Error> {
    let order: Order = record.json()?;
    if order.amount <= 0.0 {
        return Err(format!("order {} has an invalid amount", order.order_id).into());
    }
    tracing::info!(order_id = %order.order_id, amount = order.amount, "order processed");
    Ok(())
}

async fn handler(event: LambdaEvent<SqsEvent>) -> Result<BatchResponse, Error> {
    let response = BatchProcessor::new()
        .with_concurrency(4)
        .process(event.payload.records, process_order)
        .await?;
    tracing::info!(
        failed = response.batch_item_failures.len(),
        "batch finished"
    );
    Ok(response)
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    Logger::from_env().init()?;
    let service = ServiceBuilder::new()
        .layer(PowertoolsLayer::new())
        .service_fn(handler);
    lambda_runtime::run(service).await
}
