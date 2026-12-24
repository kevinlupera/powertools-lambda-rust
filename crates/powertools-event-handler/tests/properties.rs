//! Property tests for route matching.

use lambda_http::request::LambdaRequest;
use lambda_http::{Context, Error, LambdaEvent};
use powertools_event_handler::{Json, RouteRequest, Router};
use proptest::prelude::*;
use serde_json::{Value, json};
use tower_service::Service as _;

fn call(router: &Router, path: &str) -> Result<Value, Error> {
    let event = json!({
        "version": "2.0", "routeKey": "$default", "rawPath": path, "rawQueryString": "",
        "headers": {}, "requestContext": {"accountId": "1", "apiId": "a", "domainName": "d",
        "domainPrefix": "d", "http": {"method": "GET", "path": path, "protocol": "HTTP/1.1",
        "sourceIp": "1.1.1.1", "userAgent": "t"}, "requestId": "r", "routeKey": "$default",
        "stage": "$default", "time": "t", "timeEpoch": 0}, "isBase64Encoded": false
    });
    let request: LambdaRequest = serde_json::from_value(event)?;
    let mut service = router.clone().into_lambda_service();
    let runtime = tokio::runtime::Builder::new_current_thread().build()?;
    let response = runtime.block_on(service.call(LambdaEvent::new(request, Context::default())))?;
    Ok(serde_json::to_value(response)?)
}

proptest! {
    /// Any segment value reaches the handler intact, after percent-encoding.
    #[test]
    fn path_params_round_trip(user in "[a-zA-Z0-9 ._~-]{1,12}", order in "[0-9]{1,6}") {
        let router = Router::new().get("/users/<user>/orders/{order}", |r: RouteRequest| async move {
            Ok::<_, Error>(Json(json!([r.path_param("user"), r.path_param("order")])))
        });
        let encoded: String = user.chars().map(|c| if c == ' ' { "%20".to_string() } else { c.to_string() }).collect();
        let response = call(&router, &format!("/users/{encoded}/orders/{order}")).unwrap();
        let body: Value = serde_json::from_str(response["body"].as_str().unwrap()).unwrap();
        prop_assert_eq!(body, json!([user, order]));
    }

    /// A path with a different number of segments never matches.
    #[test]
    fn extra_segments_do_not_match(extra in "[a-z]{1,5}") {
        let router = Router::new().get("/a/<id>", |_r: RouteRequest| async { Ok::<_, Error>(Json(json!("hit"))) });
        let response = call(&router, &format!("/a/1/{extra}")).unwrap();
        prop_assert_eq!(&response["statusCode"], &json!(404));
    }
}
