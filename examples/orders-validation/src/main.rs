//! Example Lambda function behind an `EventBridge` rule. Every `OrderPlaced` event is checked
//! against `schemas/order_placed.json` before the handler runs, and every response against
//! `schemas/receipt.json`, so the handler can trust the shape of its input.
//!
//! Run it locally with `scripts/run-example.sh orders-validation`.

use lambda_runtime::{Error, LambdaEvent, tower::ServiceBuilder};
use powertools_lambda::PowertoolsLayer;
use powertools_lambda::logger::Logger;
use powertools_lambda::validation::{Schema, ValidationLayer, Validator, envelopes};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
struct Event {
    detail: OrderPlaced,
    #[serde(flatten)]
    rest: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Serialize, Deserialize)]
struct OrderPlaced {
    order_id: String,
    customer_id: String,
    items: Vec<Item>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Item {
    sku: String,
    quantity: u32,
    price: f64,
}

#[derive(Debug, Serialize)]
struct Receipt {
    order_id: String,
    total: f64,
}

fn handler(event: LambdaEvent<Event>) -> Receipt {
    let order = event.payload.detail;
    let total = order
        .items
        .iter()
        .map(|item| f64::from(item.quantity) * item.price)
        .sum();
    tracing::info!(order_id = %order.order_id, total, "order accepted");
    Receipt {
        order_id: order.order_id,
        total,
    }
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    Logger::from_env().init()?;
    let inbound = Validator::new(Schema::from_json(include_str!(
        "../schemas/order_placed.json"
    ))?)
    .with_envelope(envelopes::EVENTBRIDGE)?;
    let outbound = Validator::new(Schema::from_json(include_str!("../schemas/receipt.json"))?);
    let service = ServiceBuilder::new()
        .layer(PowertoolsLayer::new())
        .layer(ValidationLayer::new().inbound(inbound).outbound(outbound))
        .service_fn(|event| std::future::ready(Ok::<_, Error>(handler(event))));
    lambda_runtime::run(service).await
}
