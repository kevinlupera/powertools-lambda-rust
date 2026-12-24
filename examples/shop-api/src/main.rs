//! Shop example, HTTP API. `POST /orders` places an order and `GET /orders/<order_id>` reads
//! it. One request uses every Powertools utility:
//!
//! - **Event handler:** routes, path parameters, CORS and HTTP errors.
//! - **Validation:** the body is checked against `order_request.schema.json` (422 when wrong).
//! - **Idempotency:** a retry with the same `client_token` returns the first order; the same
//!   token with other items is refused.
//! - **Feature flags:** express checkout (staff and 25% of customers) and the shipping
//!   discount (premium and Andean countries) come from AppConfig.
//! - **Parameters:** table, queue and idempotency table names come from SSM (see `shop-core`).
//! - **Metrics, tracer and logger:** `OrdersPlaced` and `OrderTotal` in CloudWatch, an X-Ray
//!   subsegment per step, JSON logs with the request id.
//!
//! The worker (`shop-worker`) then confirms the order from SQS. Run it locally with
//! `scripts/run-example.sh shop-api`; in AWS, see `examples/shop-core/README.md`.

// Rust 1.94 needs more room for the nested futures of this handler; newer compilers do not.
#![recursion_limit = "256"]

use lambda_runtime::{Error, tower::ServiceBuilder};
use powertools_lambda::PowertoolsLayer;
use powertools_lambda::event_handler::{
    CorsConfig, Json, RouteRequest, Router, ServiceError, StatusCode,
};
use powertools_lambda::idempotency::{Idempotency, IdempotencyConfig, IdempotencyError, RunError};
use powertools_lambda::logger::Logger;
use powertools_lambda::metrics::{Metrics, Unit};
use powertools_lambda::tracer::{Tracer, put_annotation};
use powertools_lambda::validation::{Schema, ValidationError};
use serde::Serialize;
use serde_json::{Value, json};
use shop_core::{
    NewOrder, ORDER_REQUEST_SCHEMA, Order, OrderPlaced, RecordStore, Shop, customer_number,
};
use tracing_subscriber::prelude::*;

/// What `POST /orders` answers.
#[derive(Debug, Serialize, serde::Deserialize)]
struct Placed {
    order: Order,
    express_checkout: bool,
    holiday_banner: bool,
}

#[derive(Clone)]
struct Api {
    shop: Shop,
    schema: Schema,
    idempotency: Idempotency<RecordStore>,
    metrics: Metrics,
}

fn invalid(error: &ValidationError) -> ServiceError {
    ServiceError::new(StatusCode::UNPROCESSABLE_ENTITY, error.to_string())
}

fn http_error(error: RunError<ServiceError>) -> ServiceError {
    match error {
        RunError::Handler(error) => error,
        RunError::Idempotency(IdempotencyError::AlreadyInProgress { .. }) => {
            ServiceError::new(StatusCode::CONFLICT, "this order is being placed right now")
        }
        RunError::Idempotency(IdempotencyError::Validation { .. }) => ServiceError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "client_token was already used for a different order",
        ),
        RunError::Idempotency(error) => {
            tracing::error!(%error, "idempotency failed");
            ServiceError::internal_server_error("could not place the order")
        }
    }
}

/// Runs once per `client_token`.
#[tracing::instrument(skip_all, fields(annotation.customer_id = %new.customer_id))]
async fn place(api: &Api, new: NewOrder) -> Result<Placed, ServiceError> {
    let context = json!({
        "customer_id": new.customer_id,
        "customer_number": customer_number(&new.customer_id),
        "country": new.country,
        "tier": new.tier,
    });
    let flags = &api.shop.flags;
    let discount: u32 = flags
        .evaluate_as("shipping_discount_percent", &context, 0)
        .await;
    let express_checkout = flags
        .evaluate_bool("express_checkout", &context, false)
        .await;
    let holiday_banner = flags.evaluate_bool("holiday_banner", &context, false).await;

    let subtotal: f64 = new
        .items
        .iter()
        .map(|item| f64::from(item.quantity) * item.unit_price)
        .sum();
    let shipping = 5.0 * (1.0 - f64::from(discount) / 100.0);
    let order = Order {
        order_id: format!("o-{}", new.client_token),
        customer_id: new.customer_id,
        items: new.items,
        subtotal,
        shipping_discount_percent: discount,
        total: ((subtotal + shipping) * 100.0).round() / 100.0,
        status: "PLACED".into(),
    };
    put_annotation("express_checkout", express_checkout);
    save(api, &order).await?;

    let metrics = &api.metrics;
    let recorded = metrics
        .add_metric("OrdersPlaced", 1.0, Unit::Count)
        .and_then(|()| metrics.add_metric("OrderTotal", order.total, Unit::None));
    if let Err(error) = recorded {
        tracing::warn!(%error, "metric not recorded");
    }
    metrics.add_metadata("order_id", order.order_id.as_str());
    tracing::info!(
        order_id = %order.order_id,
        total = order.total,
        discount,
        express_checkout,
        "order placed"
    );
    Ok(Placed {
        order,
        express_checkout,
        holiday_banner,
    })
}

#[tracing::instrument(skip_all, fields(annotation.order_id = %order.order_id))]
async fn save(api: &Api, order: &Order) -> Result<(), ServiceError> {
    let message = OrderPlaced {
        order_id: order.order_id.clone(),
        customer_id: order.customer_id.clone(),
        total: order.total,
    };
    let stored = match api.shop.backend.save(order).await {
        Ok(()) => api.shop.backend.publish(&message).await,
        Err(error) => Err(error),
    };
    stored.map_err(|error| {
        tracing::error!(%error, "order not stored");
        ServiceError::internal_server_error("could not place the order")
    })
}

async fn post_order(
    api: Api,
    request: RouteRequest,
) -> Result<(StatusCode, Json<Placed>), ServiceError> {
    let body: Value = api
        .schema
        .validate_json(&request.body_text())
        .map_err(|error| invalid(&error))?;
    let new: NewOrder = serde_json::from_value(body.clone())
        .map_err(|error| ServiceError::bad_request(error.to_string()))?;
    let deadline = request.lambda_context().deadline;
    let placed = api
        .idempotency
        .run(&body, Some(deadline), || place(&api, new))
        .await
        .map_err(http_error)?;
    Ok((StatusCode::CREATED, Json(placed)))
}

async fn get_order(api: Api, request: RouteRequest) -> Result<Json<Order>, ServiceError> {
    let order_id = request
        .path_param("order_id")
        .unwrap_or_default()
        .to_string();
    let found = api.shop.backend.load(&order_id).await.map_err(|error| {
        tracing::error!(%error, "order not read");
        ServiceError::internal_server_error("could not read the order")
    })?;
    found
        .map(Json)
        .ok_or_else(|| ServiceError::not_found(format!("order {order_id} not found")))
}

fn app(api: &Api) -> Router {
    let post = api.clone();
    let get = api.clone();
    Router::new()
        .post("/orders", move |request: RouteRequest| {
            post_order(post.clone(), request)
        })
        .get("/orders/<order_id>", move |request: RouteRequest| {
            get_order(get.clone(), request)
        })
        .with_cors(CorsConfig::new())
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
    let config = IdempotencyConfig::new()
        .with_event_key_jmespath("client_token")?
        .with_payload_validation_jmespath("items")?;
    let api = Api {
        idempotency: Idempotency::new(shop.records.clone())
            .with_config(config)
            .with_handler_name("place_order"),
        shop,
        schema: Schema::from_json(ORDER_REQUEST_SCHEMA)?,
        metrics: metrics.clone(),
    };
    let service = ServiceBuilder::new()
        .layer(PowertoolsLayer::new().with_hook(metrics).with_hook(tracer))
        .service(app(&api).into_lambda_service());
    lambda_runtime::run(service).await
}
