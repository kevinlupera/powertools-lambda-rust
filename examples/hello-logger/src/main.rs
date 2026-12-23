//! Example Lambda function that logs with the Powertools logger.
//!
//! Try it locally with cargo lambda:
//!
//! ```text
//! POWERTOOLS_SERVICE_NAME=orders cargo lambda watch
//! cargo lambda invoke hello-logger --data-ascii '{"order_id":"123","items":3}'
//! ```

use lambda_runtime::{Error, LambdaEvent, tower::ServiceBuilder};
use powertools_lambda::{PowertoolsLayer, logger::Logger};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
struct Order {
    order_id: String,
    items: u32,
}

#[derive(Debug, Serialize)]
struct Receipt {
    order_id: String,
    accepted: bool,
}

async fn handler(event: LambdaEvent<Order>) -> Result<Receipt, Error> {
    let order = event.payload;
    tracing::info!(order_id = %order.order_id, items = order.items, "processing order");

    if order.items == 0 {
        tracing::warn!(order_id = %order.order_id, "empty order rejected");
        return Ok(Receipt {
            order_id: order.order_id,
            accepted: false,
        });
    }

    tracing::debug!("only shown when POWERTOOLS_LOG_LEVEL=DEBUG");
    Ok(Receipt {
        order_id: order.order_id,
        accepted: true,
    })
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    Logger::from_env().init()?;
    let service = ServiceBuilder::new()
        .layer(PowertoolsLayer::new())
        .service_fn(handler);
    lambda_runtime::run(service).await
}
