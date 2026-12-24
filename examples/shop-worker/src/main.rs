//! Shop example, SQS worker. Confirms the orders that `shop-api` placed. One batch uses every
//! Powertools utility that fits a queue consumer:
//!
//! - **Batch:** each message is processed on its own; only the bad ones go back to the queue
//!   (`ReportBatchItemFailures`), and after a few tries to the dead-letter queue.
//! - **Validation:** each message is checked against `order_message.schema.json`.
//! - **Idempotency:** SQS can deliver a message twice; each order is confirmed once.
//! - **Parameters:** the payment key comes from Secrets Manager, cached between invocations.
//! - **Feature flags:** customers with express checkout also get express shipping.
//! - **Metrics, tracer and logger:** `OrdersConfirmed` and `OrdersRejected`, an X-Ray
//!   subsegment per order, JSON logs.
//!
//! Run it locally with `scripts/run-example.sh shop-worker`.

// Rust 1.94 needs more room for the nested futures of this handler; newer compilers do not.
#![recursion_limit = "256"]

use lambda_runtime::{Error, LambdaEvent, tower::ServiceBuilder};
use powertools_lambda::PowertoolsLayer;
use powertools_lambda::batch::{BatchProcessor, BatchResponse, SqsEvent, SqsRecord};
use powertools_lambda::idempotency::{Idempotency, IdempotencyConfig, RunError};
use powertools_lambda::logger::Logger;
use powertools_lambda::metrics::{Metrics, Unit};
use powertools_lambda::tracer::{Tracer, put_annotation};
use powertools_lambda::validation::Schema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use shop_core::{ORDER_MESSAGE_SCHEMA, OrderPlaced, RecordStore, Shop, customer_number};
use tracing_subscriber::prelude::*;

#[derive(Clone)]
struct Worker {
    shop: Shop,
    schema: Schema,
    idempotency: Idempotency<RecordStore>,
    metrics: Metrics,
}

/// What the idempotency record keeps for a confirmed order.
#[derive(Debug, Serialize, Deserialize)]
struct Confirmation {
    order_id: String,
    payment_reference: String,
    express_shipping: bool,
}

fn count(metrics: &Metrics, name: &str) {
    if let Err(error) = metrics.add_metric(name, 1.0, Unit::Count) {
        tracing::warn!(%error, "metric not recorded");
    }
}

/// Runs once per order, however many times SQS delivers it.
#[tracing::instrument(skip_all, fields(annotation.order_id = %message.order_id))]
async fn confirm(worker: &Worker, message: OrderPlaced) -> Result<Confirmation, Error> {
    // Cached by the provider: Secrets Manager is called at most every 5 seconds.
    let key = worker.shop.secrets.get(&worker.shop.payment_secret).await?;
    let payment_reference = format!("pay-{}-{}", key.len(), message.order_id);
    // Customers with express checkout also get express shipping.
    let context = json!({
        "customer_id": message.customer_id,
        "customer_number": customer_number(&message.customer_id),
    });
    let express_shipping = worker
        .shop
        .flags
        .evaluate_bool("express_checkout", &context, false)
        .await;
    worker.shop.backend.confirm(&message.order_id).await?;
    put_annotation("express_shipping", express_shipping);
    count(&worker.metrics, "OrdersConfirmed");
    tracing::info!(
        order_id = %message.order_id,
        total = message.total,
        express_shipping,
        "order confirmed"
    );
    Ok(Confirmation {
        order_id: message.order_id,
        payment_reference,
        express_shipping,
    })
}

/// One SQS message. An error sends only this message back to the queue.
async fn process(worker: Worker, record: SqsRecord) -> Result<(), Error> {
    let body = record.body.unwrap_or_default();
    let message = match worker.schema.validate_json(&body) {
        Ok(message) => message,
        Err(error) => {
            count(&worker.metrics, "OrdersRejected");
            tracing::error!(%error, "invalid order message");
            return Err(error.into());
        }
    };
    let order: OrderPlaced = serde_json::from_value(message.clone())?;
    let confirmation = worker
        .idempotency
        .run(&message, None, || confirm(&worker, order))
        .await
        .map_err(|error| match error {
            RunError::Handler(error) => error,
            RunError::Idempotency(error) => error.into(),
        })?;
    tracing::debug!(reference = %confirmation.payment_reference, "payment reference");
    Ok(())
}

async fn handler(worker: Worker, event: LambdaEvent<SqsEvent>) -> Result<BatchResponse, Error> {
    let records = event.payload.records;
    tracing::info!(messages = records.len(), "batch received");
    let response = BatchProcessor::new()
        .with_concurrency(4)
        .process(records, |record| process(worker.clone(), record))
        .await?;
    tracing::info!(
        failed = response.batch_item_failures.len(),
        "batch finished"
    );
    Ok(response)
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    let tracer = Tracer::from_env();
    tracing_subscriber::registry()
        .with(Logger::from_env().into_layer())
        .with(tracer.layer())
        .try_init()?;
    let shop = Shop::from_env().await?;
    let metrics = Metrics::from_env()?.with_cold_start_metric(true);
    let config = IdempotencyConfig::new().with_event_key_jmespath("order_id")?;
    let worker = Worker {
        idempotency: Idempotency::new(shop.records.clone())
            .with_config(config)
            .with_handler_name("confirm_order"),
        shop,
        schema: Schema::from_json(ORDER_MESSAGE_SCHEMA)?,
        metrics: metrics.clone(),
    };
    let service = ServiceBuilder::new()
        .layer(PowertoolsLayer::new().with_hook(metrics).with_hook(tracer))
        .service_fn(move |event| handler(worker.clone(), event));
    lambda_runtime::run(service).await
}
