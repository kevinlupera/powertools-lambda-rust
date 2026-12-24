//! Example Lambda function that charges an order once, however many times the same request
//! arrives, with the Powertools idempotency utility.
//!
//! With `IDEMPOTENCY_TABLE_NAME` set, records go to that DynamoDB table (partition key `id`,
//! TTL on `expiration`). Without it, they stay in memory, which is enough for
//! `scripts/run-example.sh orders-idempotency`.

use lambda_runtime::{Error, LambdaEvent, tower::ServiceBuilder};
use powertools_lambda::PowertoolsLayer;
use powertools_lambda::idempotency::{
    DynamoDbStore, Idempotency, IdempotencyConfig, IdempotencyLayer, MemoryStore, PersistenceStore,
};
use powertools_lambda::logger::Logger;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
struct Charge {
    order_id: String,
    amount: f64,
}

#[derive(Debug, Serialize, Deserialize)]
struct Receipt {
    order_id: String,
    charged: f64,
    charge_id: String,
}

/// Runs once per `order_id`: a retried request gets the stored receipt instead.
fn charge(event: LambdaEvent<Charge>) -> Result<Receipt, Error> {
    let order = event.payload;
    if order.amount <= 0.0 {
        return Err(format!("invalid amount for {}", order.order_id).into());
    }
    tracing::info!(order_id = %order.order_id, amount = order.amount, "charging order");
    Ok(Receipt {
        charge_id: format!("ch_{}", event.context.request_id),
        order_id: order.order_id,
        charged: order.amount,
    })
}

async fn serve<S: PersistenceStore + Clone>(store: S) -> Result<(), Error> {
    let config = IdempotencyConfig::new()
        .with_event_key_jmespath("order_id")?
        .with_payload_validation_jmespath("amount")?;
    let idempotency = Idempotency::new(store).with_config(config);
    let service = ServiceBuilder::new()
        .layer(PowertoolsLayer::new())
        .layer(IdempotencyLayer::new(idempotency))
        .service_fn(|event| std::future::ready(charge(event)));
    lambda_runtime::run(service).await
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    Logger::from_env().init()?;
    if let Ok(table) = std::env::var("IDEMPOTENCY_TABLE_NAME") {
        serve(DynamoDbStore::from_env(table).await).await
    } else {
        tracing::warn!("IDEMPOTENCY_TABLE_NAME not set: records are kept in memory");
        serve(MemoryStore::new()).await
    }
}
