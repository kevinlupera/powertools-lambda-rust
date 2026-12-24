//! Example Lambda function that logs with the Powertools logger and sends AWS X-Ray
//! subsegments with the Powertools tracer.
//!
//! In AWS, turn on active tracing for the function. Run it locally with
//! `scripts/run-example.sh payments-tracer`, which also starts a fake X-Ray daemon.

use lambda_runtime::{Error, LambdaEvent, tower::ServiceBuilder};
use powertools_lambda::PowertoolsLayer;
use powertools_lambda::logger::Logger;
use powertools_lambda::tracer::{Tracer, put_annotation, put_metadata};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tracing_subscriber::prelude::*;

#[derive(Debug, Deserialize)]
struct Payment {
    payment_id: String,
    amount: f64,
}

#[derive(Debug, Serialize)]
struct Receipt {
    payment_id: String,
    status: &'static str,
}

/// Each `#[tracing::instrument]` span becomes an X-Ray subsegment named `## <function>`.
/// Fields named `annotation.<key>` are indexed in X-Ray, so you can search traces by them.
#[tracing::instrument(skip_all, fields(annotation.payment_id = %payment.payment_id))]
fn charge(payment: &Payment) -> &'static str {
    let status = if payment.amount > 1000.0 {
        "review"
    } else {
        "paid"
    };
    put_annotation("PaymentStatus", status);
    put_metadata(
        "gateway_response",
        json!({"status": status, "amount": payment.amount}),
    );
    tracing::info!(payment_id = %payment.payment_id, status, "payment processed");
    status
}

/// An error marks the `## handler` subsegment as a fault and records the error in X-Ray.
fn handler(event: LambdaEvent<Payment>) -> Result<Receipt, Error> {
    if event.payload.amount <= 0.0 {
        return Err(format!("invalid amount for {}", event.payload.payment_id).into());
    }
    let status = charge(&event.payload);
    Ok(Receipt {
        payment_id: event.payload.payment_id,
        status,
    })
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    let tracer = Tracer::from_env();
    tracing_subscriber::registry()
        .with(Logger::from_env().into_layer())
        .with(tracer.layer())
        .try_init()?;
    let service = ServiceBuilder::new()
        .layer(PowertoolsLayer::new().with_hook(tracer))
        .service_fn(|event| std::future::ready(handler(event)));
    lambda_runtime::run(service).await
}
