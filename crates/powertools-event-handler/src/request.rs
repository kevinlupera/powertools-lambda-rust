use std::collections::HashMap;

use lambda_http::http::{HeaderMap, Method};
use lambda_http::{Body, Context, Request, RequestExt};
use serde::de::DeserializeOwned;

use crate::error::ServiceError;

/// The request a route receives: the HTTP request plus the path parameters the route matched.
#[derive(Debug)]
pub struct RouteRequest {
    request: Request,
    path: String,
    params: HashMap<String, String>,
}

impl RouteRequest {
    pub(crate) fn new(request: Request, path: String, params: HashMap<String, String>) -> Self {
        Self {
            request,
            path,
            params,
        }
    }

    /// A path parameter: `todo_id` for the route `/todos/<todo_id>`. Percent-decoded.
    #[must_use]
    pub fn path_param(&self, name: &str) -> Option<&str> {
        self.params.get(name).map(String::as_str)
    }

    /// Every path parameter.
    #[must_use]
    pub fn path_params(&self) -> &HashMap<String, String> {
        &self.params
    }

    /// The first value of a query string parameter.
    #[must_use]
    pub fn query(&self, name: &str) -> Option<String> {
        self.request
            .query_string_parameters_ref()
            .and_then(|q| q.first(name))
            .map(str::to_string)
    }

    /// Every value of a repeated query string parameter.
    #[must_use]
    pub fn query_all(&self, name: &str) -> Vec<String> {
        self.request
            .query_string_parameters_ref()
            .and_then(|q| q.all(name))
            .map(|values| values.into_iter().map(str::to_string).collect())
            .unwrap_or_default()
    }

    /// A header value, when it is valid text.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.request
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
    }

    /// All headers.
    #[must_use]
    pub fn headers(&self) -> &HeaderMap {
        self.request.headers()
    }

    /// The HTTP method.
    #[must_use]
    pub fn method(&self) -> &Method {
        self.request.method()
    }

    /// The path the router matched, without stage or stripped prefixes.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The body as text; empty when there is none. Base64 bodies arrive already decoded.
    #[must_use]
    pub fn body_text(&self) -> String {
        match self.request.body() {
            Body::Text(text) => text.clone(),
            Body::Binary(bytes) => String::from_utf8_lossy(bytes).into_owned(),
            _ => String::new(),
        }
    }

    /// The body parsed as JSON.
    ///
    /// # Errors
    ///
    /// A 400 [`ServiceError`] when the body is not valid JSON for `T`.
    pub fn json<T: DeserializeOwned>(&self) -> Result<T, ServiceError> {
        let body = self.request.body();
        let bytes: &[u8] = body.as_ref();
        serde_json::from_slice(bytes)
            .map_err(|error| ServiceError::bad_request(format!("invalid JSON body: {error}")))
    }

    /// The Lambda invocation context.
    #[must_use]
    pub fn lambda_context(&self) -> Context {
        self.request.lambda_context()
    }

    /// The underlying `lambda_http` request, for anything not covered here (request context,
    /// authorizer claims, stage variables).
    #[must_use]
    pub fn request(&self) -> &Request {
        &self.request
    }

    /// Takes the underlying request.
    #[must_use]
    pub fn into_request(self) -> Request {
        self.request
    }
}
