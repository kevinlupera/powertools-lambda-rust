---
name: powertools-rust-event-handler
description: Builds a REST API on an AWS Lambda function written in Rust with the powertools-lambda event handler, behind API Gateway REST or HTTP APIs, an Application Load Balancer or a Function URL. Use when the user asks for routes, a REST or HTTP API, path parameters, CORS, or to match the Powertools event handler (APIGatewayRestResolver) from Python or TypeScript.
---

# REST API on a Rust Lambda with powertools-lambda

## 1. Dependencies

```toml
powertools-lambda = { version = "0.1", features = ["logger", "event-handler"] }   # or the git repo until published
```

The same binary works behind any of the four sources; nothing changes in the code.

## 2. Handlers

```rust
use powertools_lambda::event_handler::{Json, RouteRequest, ServiceError, StatusCode};

async fn get_order(request: RouteRequest) -> Result<Json<Order>, ServiceError> {
    let id = request.path_param("order_id").unwrap_or_default();
    load(id).await.map(Json).ok_or_else(|| ServiceError::not_found(format!("order {id} not found")))
}

async fn create_order(request: RouteRequest) -> Result<(StatusCode, Json<Order>), lambda_http::Error> {
    let input: NewOrder = request.json()?;          // invalid JSON → 400 with a message
    Ok((StatusCode::CREATED, Json(save(input).await?)))
}
```

- Return `ServiceError` for answers the client should see (400, 401, 403, 404, 408, 413, 500,
  503, or `ServiceError::new(status, msg)`). Any other error fails the invocation, unless an
  `exception_handler::<ThatError, _, _>` turns it into a response.
- Shared state (SDK clients, tables): build it once in `main` and move an `Arc` into closures.

## 3. Router and `main`

```rust
let app = Router::new()
    .get("/orders/<order_id>", get_order)
    .post("/orders", create_order)
    .with_cors(CorsConfig::new().allow_origin("https://app.example.com"));
let service = ServiceBuilder::new()
    .layer(PowertoolsLayer::new())
    .service(app.into_lambda_service());
lambda_runtime::run(service).await
```

- Routes are tried in the order they are added. `<name>` and `{name}` are path parameters.
- With a custom domain base path, add `.with_strip_prefix("/v1")`. REST API stage names are
  already removed.
- Infrastructure: one `{proxy+}` (REST) or `$default` / `ANY /{proxy+}` (HTTP API) route to the
  function, so routing happens in Rust.

## 4. Verify

- Unit tests: build events as JSON, parse them with `lambda_http::request::from_str` or into
  `LambdaRequest`, and call `app.into_lambda_service()`; check `statusCode` and `body`.
- Locally: `scripts/run-example.sh todos-api` in this repo shows the full flow.
- Check the 404 body is `{"statusCode":404,"message":"Not found"}` and CORS preflight returns
  204 with `Access-Control-Allow-Methods`.
