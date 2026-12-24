//! The router against real event shapes from each source, checked on the response each source
//! receives.

use lambda_http::request::LambdaRequest;
use lambda_http::{Context, Error, LambdaEvent};
use powertools_event_handler::{CorsConfig, Json, RouteRequest, Router, ServiceError, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use tower_service::Service as _;

#[derive(Debug, Clone, Copy)]
enum Source {
    RestApi,
    HttpApi,
    Alb,
    FunctionUrl,
}

const ALL: [Source; 4] = [
    Source::RestApi,
    Source::HttpApi,
    Source::Alb,
    Source::FunctionUrl,
];

fn event(
    source: Source,
    method: &str,
    path: &str,
    query: &str,
    headers: &Value,
    body: Option<&str>,
) -> Value {
    let query_map: serde_json::Map<String, Value> = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (k.to_string(), Value::from(v)))
        .collect();
    let query_value = if query_map.is_empty() {
        Value::Null
    } else {
        Value::Object(query_map.clone())
    };
    match source {
        Source::RestApi => json!({
            "resource": "/{proxy+}",
            "path": path,
            "httpMethod": method,
            "headers": headers,
            "multiValueHeaders": {},
            "queryStringParameters": query_value,
            "multiValueQueryStringParameters": query_map.iter().map(|(k, v)| (k.clone(), json!([v]))).collect::<serde_json::Map<_, _>>(),
            "pathParameters": {"proxy": path.trim_start_matches('/')},
            "stageVariables": null,
            "requestContext": {
                "accountId": "123456789012", "resourceId": "abc", "stage": "prod",
                "requestId": "req-rest", "identity": {"sourceIp": "1.2.3.4"},
                "resourcePath": "/{proxy+}", "httpMethod": method, "apiId": "api",
                "path": format!("/prod{path}")
            },
            "body": body,
            "isBase64Encoded": false
        }),
        Source::HttpApi | Source::FunctionUrl => {
            let domain = if matches!(source, Source::HttpApi) {
                "api.execute-api.us-east-1.amazonaws.com"
            } else {
                "abc.lambda-url.us-east-1.on.aws"
            };
            json!({
                "version": "2.0",
                "routeKey": "$default",
                "rawPath": path,
                "rawQueryString": query,
                "headers": headers,
                "queryStringParameters": query_value,
                "requestContext": {
                    "accountId": "123456789012", "apiId": "api", "domainName": domain,
                    "domainPrefix": "api",
                    "http": {"method": method, "path": path, "protocol": "HTTP/1.1",
                             "sourceIp": "1.2.3.4", "userAgent": "test"},
                    "requestId": "req-v2", "routeKey": "$default", "stage": "$default",
                    "time": "24/Dec/2026:12:00:00 +0000", "timeEpoch": 1_798_113_600_000_u64
                },
                "body": body,
                "isBase64Encoded": false
            })
        }
        Source::Alb => json!({
            "requestContext": {"elb": {"targetGroupArn": "arn:aws:elasticloadbalancing:us-east-1:123456789012:targetgroup/t/1"}},
            "httpMethod": method,
            "path": path,
            "queryStringParameters": query_map,
            "headers": headers,
            "body": body.unwrap_or(""),
            "isBase64Encoded": false
        }),
    }
}

#[derive(Debug, Deserialize)]
struct NewTodo {
    title: String,
}

#[derive(Debug)]
struct Teapot;

impl std::fmt::Display for Teapot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("I am a teapot")
    }
}

impl std::error::Error for Teapot {}

fn app() -> Router {
    Router::new()
        .get("/todos", |request: RouteRequest| async move {
            let limit = request.query("limit").unwrap_or_else(|| "10".into());
            Ok::<_, Error>(Json(json!({"todos": [], "limit": limit})))
        })
        .get("/todos/<todo_id>", |request: RouteRequest| async move {
            let id = request
                .path_param("todo_id")
                .unwrap_or_default()
                .to_string();
            if id == "0" {
                return Err(ServiceError::not_found(format!("todo {id} not found")).into());
            }
            Ok::<_, Error>(Json(json!({"id": id})))
        })
        .post("/todos", |request: RouteRequest| async move {
            let todo: NewTodo = request.json()?;
            Ok::<_, Error>((StatusCode::CREATED, Json(json!({"title": todo.title}))))
        })
        .get("/teapot", |_request: RouteRequest| async {
            Err::<Json<Value>, Error>(Box::new(Teapot))
        })
        .get("/crash", |_request: RouteRequest| async {
            Err::<Json<Value>, Error>("database down".into())
        })
        .exception_handler(|_error: &Teapot| {
            (
                StatusCode::IM_A_TEAPOT,
                json!({"message": "short and stout"}),
            )
        })
        .with_strip_prefix("/v1")
}

async fn invoke(router: &Router, event: Value) -> Result<Value, Error> {
    let request: LambdaRequest = serde_json::from_value(event)?;
    let mut service = router.clone().into_lambda_service();
    let response = service
        .call(LambdaEvent::new(request, Context::default()))
        .await?;
    Ok(serde_json::to_value(response)?)
}

fn summary(response: &Value) -> Value {
    let header = |name: &str| {
        response["headers"][name]
            .as_str()
            .map(str::to_string)
            .or_else(|| {
                response["multiValueHeaders"][name][0]
                    .as_str()
                    .map(str::to_string)
            })
    };
    json!({
        "status": response["statusCode"],
        "content_type": header("content-type"),
        "body": serde_json::from_str::<Value>(response["body"].as_str().unwrap_or("null")).unwrap_or(Value::Null),
    })
}

#[tokio::test]
async fn every_source_routes_the_same_way() {
    let router = app();
    for source in ALL {
        let get = invoke(
            &router,
            event(source, "GET", "/todos/7", "", &json!({}), None),
        )
        .await
        .unwrap();
        assert_eq!(
            summary(&get),
            json!({"status": 200, "content_type": "application/json", "body": {"id": "7"}}),
            "{source:?}"
        );

        let query = invoke(
            &router,
            event(source, "GET", "/todos", "limit=5", &json!({}), None),
        )
        .await
        .unwrap();
        assert_eq!(
            summary(&query)["body"],
            json!({"todos": [], "limit": "5"}),
            "{source:?}"
        );

        let created = invoke(
            &router,
            event(
                source,
                "POST",
                "/todos",
                "",
                &json!({"content-type": "application/json"}),
                Some(r#"{"title":"ship it"}"#),
            ),
        )
        .await
        .unwrap();
        assert_eq!(
            summary(&created),
            json!({"status": 201, "content_type": "application/json", "body": {"title": "ship it"}}),
            "{source:?}"
        );

        let bad = invoke(
            &router,
            event(source, "POST", "/todos", "", &json!({}), Some("not json")),
        )
        .await
        .unwrap();
        assert_eq!(summary(&bad)["status"], 400, "{source:?}");

        let missing = invoke(
            &router,
            event(source, "GET", "/todos/0", "", &json!({}), None),
        )
        .await
        .unwrap();
        assert_eq!(
            summary(&missing),
            json!({"status": 404, "content_type": "application/json", "body": {"statusCode": 404, "message": "todo 0 not found"}}),
            "{source:?}"
        );

        let unknown = invoke(
            &router,
            event(source, "DELETE", "/todos/7", "", &json!({}), None),
        )
        .await
        .unwrap();
        assert_eq!(
            summary(&unknown)["body"],
            json!({"statusCode": 404, "message": "Not found"}),
            "{source:?}"
        );

        let stripped = invoke(
            &router,
            event(source, "GET", "/v1/todos/9", "", &json!({}), None),
        )
        .await
        .unwrap();
        assert_eq!(summary(&stripped)["body"], json!({"id": "9"}), "{source:?}");

        let teapot = invoke(
            &router,
            event(source, "GET", "/teapot", "", &json!({}), None),
        )
        .await
        .unwrap();
        assert_eq!(summary(&teapot)["status"], 418, "{source:?}");

        let crash = invoke(
            &router,
            event(source, "GET", "/crash", "", &json!({}), None),
        )
        .await;
        assert_eq!(
            crash.map_err(|e| e.to_string()),
            Err("database down".to_string()),
            "{source:?}"
        );
    }
}

#[tokio::test]
async fn responses_use_each_sources_own_format() {
    let router = app();
    let mut shapes = serde_json::Map::new();
    for source in ALL {
        let response = invoke(
            &router,
            event(source, "GET", "/todos/7", "", &json!({}), None),
        )
        .await
        .unwrap();
        shapes.insert(format!("{source:?}"), response);
    }
    insta::assert_json_snapshot!(shapes);
}

#[tokio::test]
async fn cors_headers_and_preflight() {
    let router = app().with_cors(
        CorsConfig::new()
            .allow_origin("https://www.example.com")
            .extra_origins(["https://admin.example.com"])
            .max_age(300),
    );
    let origin = json!({"origin": "https://admin.example.com"});
    let get = invoke(
        &router,
        event(Source::HttpApi, "GET", "/todos/7", "", &origin, None),
    )
    .await
    .unwrap();
    assert_eq!(
        get["headers"]["access-control-allow-origin"],
        "https://admin.example.com"
    );
    assert_eq!(
        get["headers"]["access-control-allow-headers"],
        "Authorization,Content-Type,X-Amz-Date,X-Amz-Security-Token,X-Api-Key"
    );

    let preflight = invoke(
        &router,
        event(Source::HttpApi, "OPTIONS", "/todos", "", &origin, None),
    )
    .await
    .unwrap();
    assert_eq!(preflight["statusCode"], 204);
    assert_eq!(
        preflight["headers"]["access-control-allow-methods"],
        "GET,OPTIONS,POST"
    );
    assert_eq!(preflight["headers"]["access-control-max-age"], "300");

    let stranger = invoke(
        &router,
        event(
            Source::HttpApi,
            "GET",
            "/todos/7",
            "",
            &json!({"origin": "https://evil.example"}),
            None,
        ),
    )
    .await
    .unwrap();
    assert_eq!(stranger["headers"].get("access-control-allow-origin"), None);
}

#[tokio::test]
async fn custom_not_found_and_decoded_path_params() {
    let router = app().not_found(|request: RouteRequest| async move {
        Ok::<_, Error>((StatusCode::NOT_FOUND, json!({"missing": request.path()})))
    });
    let response = invoke(
        &router,
        event(Source::HttpApi, "GET", "/nope", "", &json!({}), None),
    )
    .await
    .unwrap();
    assert_eq!(summary(&response)["body"], json!({"missing": "/nope"}));

    let encoded = invoke(
        &router,
        event(Source::HttpApi, "GET", "/todos/a%20b", "", &json!({}), None),
    )
    .await
    .unwrap();
    assert_eq!(summary(&encoded)["body"], json!({"id": "a b"}));
}
