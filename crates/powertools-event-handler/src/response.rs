use lambda_http::Body;
use lambda_http::http::header::{CONTENT_TYPE, HeaderValue};
use lambda_http::http::{Response, StatusCode};
use serde::Serialize;
use serde_json::Value;

use crate::error::ServiceError;

/// What a route returns. Implemented for the usual shapes, so a handler can return
/// `Json(todo)`, `(StatusCode::CREATED, Json(todo))`, a `serde_json::Value`, a `String` or a
/// full `Response<Body>`.
pub trait IntoResponse {
    /// Builds the HTTP response.
    fn into_response(self) -> Response<Body>;
}

/// A JSON response body, with `Content-Type: application/json`.
#[derive(Debug, Clone)]
pub struct Json<T>(pub T);

pub(crate) fn json_response(status: StatusCode, value: &impl Serialize) -> Response<Body> {
    let body = serde_json::to_string(value).unwrap_or_else(|_| "null".into());
    let mut response = Response::new(Body::Text(body));
    *response.status_mut() = status;
    response
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    response
}

/// `{"statusCode": 404, "message": "Not found"}`, the error body Powertools sends.
pub(crate) fn error_response(error: &ServiceError) -> Response<Body> {
    json_response(
        error.status(),
        &serde_json::json!({"statusCode": error.status().as_u16(), "message": error.message()}),
    )
}

impl IntoResponse for Response<Body> {
    fn into_response(self) -> Response<Body> {
        self
    }
}

impl<T: Serialize> IntoResponse for Json<T> {
    fn into_response(self) -> Response<Body> {
        json_response(StatusCode::OK, &self.0)
    }
}

impl<T: Serialize> IntoResponse for (StatusCode, Json<T>) {
    fn into_response(self) -> Response<Body> {
        json_response(self.0, &self.1.0)
    }
}

impl IntoResponse for Value {
    fn into_response(self) -> Response<Body> {
        json_response(StatusCode::OK, &self)
    }
}

impl IntoResponse for (StatusCode, Value) {
    fn into_response(self) -> Response<Body> {
        json_response(self.0, &self.1)
    }
}

impl IntoResponse for String {
    fn into_response(self) -> Response<Body> {
        let mut response = Response::new(Body::Text(self));
        response.headers_mut().insert(
            CONTENT_TYPE,
            HeaderValue::from_static("text/plain; charset=utf-8"),
        );
        response
    }
}

impl IntoResponse for &'static str {
    fn into_response(self) -> Response<Body> {
        self.to_string().into_response()
    }
}

impl IntoResponse for StatusCode {
    fn into_response(self) -> Response<Body> {
        let mut response = Response::new(Body::Empty);
        *response.status_mut() = self;
        response
    }
}

impl IntoResponse for ServiceError {
    fn into_response(self) -> Response<Body> {
        error_response(&self)
    }
}
