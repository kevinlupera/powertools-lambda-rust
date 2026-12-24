//! Example Lambda function that logs with the Powertools logger and records CloudWatch
//! metrics in Embedded Metric Format.
//!
//! Needs `POWERTOOLS_METRICS_NAMESPACE`. Run it locally with `scripts/run-example.sh orders-metrics`.

use lambda_runtime::{Error, LambdaEvent, tower::ServiceBuilder};
use powertools_lambda::PowertoolsLayer;
use powertools_lambda::logger::Logger;
use powertools_lambda::metrics::{Metrics, Unit};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
struct NewOrder {
    order_id: String,
    items: u32,
    total: f64,
}

#[derive(Debug, Serialize)]
struct Receipt {
    order_id: String,
    accepted: bool,
}

/// Business logic: decides on the order and records its metrics.
fn process(metrics: &Metrics, event: LambdaEvent<NewOrder>) -> Result<Receipt, Error> {
    let order = event.payload;
    metrics.add_metadata("order_id", order.order_id.as_str());

    if order.items == 0 {
        tracing::warn!(order_id = %order.order_id, "empty order rejected");
        metrics.add_metric("RejectedOrders", 1.0, Unit::Count)?;
        return Ok(Receipt {
            order_id: order.order_id,
            accepted: false,
        });
    }

    tracing::info!(order_id = %order.order_id, items = order.items, "order accepted");
    metrics.add_dimension("channel", "web")?;
    metrics.add_metric("AcceptedOrders", 1.0, Unit::Count)?;
    metrics.add_metric("OrderItems", f64::from(order.items), Unit::Count)?;
    metrics.add_metric("OrderTotal", order.total, Unit::None)?;
    Ok(Receipt {
        order_id: order.order_id,
        accepted: true,
    })
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    Logger::from_env().init()?;
    let metrics = Metrics::from_env()?.with_cold_start_metric(true);
    let recorder = metrics.clone();
    let service = ServiceBuilder::new()
        .layer(PowertoolsLayer::new().with_hook(metrics))
        .service_fn(move |event| std::future::ready(process(&recorder, event)));
    lambda_runtime::run(service).await
}
