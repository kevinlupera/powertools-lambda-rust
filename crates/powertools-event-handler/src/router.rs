use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context as TaskContext, Poll};

use lambda_http::http::header::HeaderValue;
use lambda_http::http::{Method, Response, StatusCode};
use lambda_http::{Adapter, Body, Error, Request, RequestExt};
use percent_encoding::percent_decode_str;

use crate::cors::CorsConfig;
use crate::error::ServiceError;
use crate::request::RouteRequest;
use crate::response::{IntoResponse, error_response};

type ResponseFuture = Pin<Box<dyn Future<Output = Result<Response<Body>, Error>> + Send>>;

/// A route handler: an async function from [`RouteRequest`] to a result whose `Ok` side
/// implements [`IntoResponse`]. Implemented for closures and `async fn`s.
pub trait Handler: Send + Sync + 'static {
    /// Handles one request.
    fn call(&self, request: RouteRequest) -> ResponseFuture;
}

impl<F, Fut, R, E> Handler for F
where
    F: Fn(RouteRequest) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<R, E>> + Send + 'static,
    R: IntoResponse,
    E: Into<Error>,
{
    fn call(&self, request: RouteRequest) -> ResponseFuture {
        let future = self(request);
        Box::pin(async move {
            future
                .await
                .map(IntoResponse::into_response)
                .map_err(Into::into)
        })
    }
}

type ExceptionHandler = Arc<dyn Fn(&Error) -> Option<Response<Body>> + Send + Sync>;

#[derive(Clone, PartialEq, Eq, Debug)]
enum Segment {
    Static(String),
    Param(String),
}

#[derive(Clone)]
struct Route {
    method: Method,
    rule: String,
    segments: Vec<Segment>,
    handler: Arc<dyn Handler>,
}

fn parse_rule(rule: &str) -> Vec<Segment> {
    rule.split('/')
        .filter(|s| !s.is_empty())
        .map(|segment| {
            let param = segment
                .strip_prefix('<')
                .and_then(|s| s.strip_suffix('>'))
                .or_else(|| segment.strip_prefix('{').and_then(|s| s.strip_suffix('}')));
            match param {
                Some(name) => Segment::Param(name.to_string()),
                None => Segment::Static(segment.to_string()),
            }
        })
        .collect()
}

fn match_segments(segments: &[Segment], path: &str) -> Option<HashMap<String, String>> {
    let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() != segments.len() {
        return None;
    }
    let mut params = HashMap::new();
    for (segment, part) in segments.iter().zip(parts) {
        match segment {
            Segment::Static(text) if text == part => {}
            Segment::Static(_) => return None,
            Segment::Param(name) => {
                let value = percent_decode_str(part).decode_utf8_lossy().into_owned();
                params.insert(name.clone(), value);
            }
        }
    }
    Some(params)
}

#[derive(Clone, Default)]
struct Inner {
    routes: Vec<Route>,
    cors: Option<CorsConfig>,
    not_found: Option<Arc<dyn Handler>>,
    exception_handlers: Vec<ExceptionHandler>,
    strip_prefixes: Vec<String>,
}

/// Routes API Gateway REST and HTTP API, ALB and Lambda Function URL requests to handlers,
/// like Powertools' `APIGatewayRestResolver` and friends. One router serves all four event
/// sources, because `lambda_http` turns each into the same `http::Request`.
///
/// - Routes: `get`, `post`, `put`, `patch`, `delete`, `route`; `<name>` (or `{name}`) segments
///   are path parameters.
/// - Unknown paths get `404 {"statusCode":404,"message":"Not found"}`, or your
///   [`not_found`](Self::not_found) handler.
/// - A handler that returns a [`ServiceError`] sends its status and message; other errors go
///   to the matching [`exception_handler`](Self::exception_handler), or fail the invocation.
/// - [`with_cors`](Self::with_cors) adds CORS headers and answers preflight `OPTIONS` requests.
///
/// ```no_run
/// use lambda_http::Error;
/// use powertools_event_handler::{Json, RouteRequest, Router, ServiceError};
/// use serde_json::{Value, json};
///
/// async fn get_todo(request: RouteRequest) -> Result<Json<Value>, Error> {
///     let id = request.path_param("todo_id").unwrap_or_default();
///     if id == "0" {
///         return Err(ServiceError::not_found(format!("todo {id} not found")).into());
///     }
///     Ok(Json(json!({"id": id, "title": "write docs"})))
/// }
///
/// # async fn run() -> Result<(), Error> {
/// let app = Router::new().get("/todos/<todo_id>", get_todo);
/// lambda_http::run(app).await
/// # }
/// ```
#[derive(Clone, Default)]
pub struct Router {
    inner: Arc<Inner>,
}

impl fmt::Debug for Router {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Router")
            .field(
                "routes",
                &self
                    .inner
                    .routes
                    .iter()
                    .map(|r| format!("{} {}", r.method, r.rule))
                    .collect::<Vec<_>>(),
            )
            .field("cors", &self.inner.cors)
            .field("strip_prefixes", &self.inner.strip_prefixes)
            .finish_non_exhaustive()
    }
}

impl Router {
    /// A router with no routes.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn change(mut self, apply: impl FnOnce(&mut Inner)) -> Self {
        apply(Arc::make_mut(&mut self.inner));
        self
    }

    /// Adds a route for `method` and `rule`, such as `/todos/<todo_id>`. Routes are tried in
    /// the order they were added.
    #[must_use]
    pub fn route(self, method: Method, rule: &str, handler: impl Handler) -> Self {
        let route = Route {
            method,
            rule: rule.to_string(),
            segments: parse_rule(rule),
            handler: Arc::new(handler),
        };
        self.change(|inner| inner.routes.push(route))
    }

    /// Adds a `GET` route.
    #[must_use]
    pub fn get(self, rule: &str, handler: impl Handler) -> Self {
        self.route(Method::GET, rule, handler)
    }

    /// Adds a `POST` route.
    #[must_use]
    pub fn post(self, rule: &str, handler: impl Handler) -> Self {
        self.route(Method::POST, rule, handler)
    }

    /// Adds a `PUT` route.
    #[must_use]
    pub fn put(self, rule: &str, handler: impl Handler) -> Self {
        self.route(Method::PUT, rule, handler)
    }

    /// Adds a `PATCH` route.
    #[must_use]
    pub fn patch(self, rule: &str, handler: impl Handler) -> Self {
        self.route(Method::PATCH, rule, handler)
    }

    /// Adds a `DELETE` route.
    #[must_use]
    pub fn delete(self, rule: &str, handler: impl Handler) -> Self {
        self.route(Method::DELETE, rule, handler)
    }

    /// Adds CORS headers to every response and answers preflight requests.
    #[must_use]
    pub fn with_cors(self, cors: CorsConfig) -> Self {
        self.change(|inner| inner.cors = Some(cors))
    }

    /// Handles requests no route matches, instead of the default 404.
    #[must_use]
    pub fn not_found(self, handler: impl Handler) -> Self {
        self.change(|inner| inner.not_found = Some(Arc::new(handler)))
    }

    /// Turns errors of type `E` returned by any route into a response, like Powertools'
    /// `@app.exception_handler(E)`.
    #[must_use]
    pub fn exception_handler<E, F, R>(self, handler: F) -> Self
    where
        E: std::error::Error + 'static,
        F: Fn(&E) -> R + Send + Sync + 'static,
        R: IntoResponse,
    {
        let handler: ExceptionHandler = Arc::new(move |error: &Error| {
            error
                .downcast_ref::<E>()
                .map(|e| handler(e).into_response())
        });
        self.change(|inner| inner.exception_handlers.push(handler))
    }

    /// Removes a base path, such as a custom domain mapping (`/v1`), before matching routes.
    #[must_use]
    pub fn with_strip_prefix(self, prefix: impl Into<String>) -> Self {
        let prefix = prefix.into().trim_end_matches('/').to_string();
        self.change(|inner| inner.strip_prefixes.push(prefix))
    }

    /// The router as a `Service<LambdaEvent<LambdaRequest>>`, so it can sit inside
    /// `PowertoolsLayer` and run with `lambda_runtime::run`.
    #[must_use]
    pub fn into_lambda_service(self) -> Adapter<'static, Response<Body>, Self> {
        Adapter::from(self)
    }

    fn resolve_path<'a>(&self, path: &'a str) -> &'a str {
        for prefix in &self.inner.strip_prefixes {
            if let Some(rest) = path.strip_prefix(prefix.as_str())
                && (rest.is_empty() || rest.starts_with('/'))
            {
                return if rest.is_empty() { "/" } else { rest };
            }
        }
        path
    }

    async fn dispatch(self, request: Request) -> Result<Response<Body>, Error> {
        let raw = request.raw_http_path();
        let raw = if raw.is_empty() {
            request.uri().path().to_string()
        } else {
            raw.to_string()
        };
        let path = self.resolve_path(&raw).to_string();
        let method = request.method().clone();
        let request_headers = request.headers().clone();

        let mut matched = None;
        let mut path_methods = BTreeSet::new();
        for route in &self.inner.routes {
            if let Some(params) = match_segments(&route.segments, &path) {
                path_methods.insert(route.method.to_string());
                if route.method == method && matched.is_none() {
                    matched = Some((Arc::clone(&route.handler), params));
                }
            }
        }

        let mut response = match matched {
            Some((handler, params)) => {
                let result = handler.call(RouteRequest::new(request, path, params)).await;
                match result {
                    Ok(response) => response,
                    Err(error) => self.handle_error(error)?,
                }
            }
            None if method == Method::OPTIONS
                && self.inner.cors.is_some()
                && !path_methods.is_empty() =>
            {
                path_methods.insert("OPTIONS".into());
                let mut response = StatusCode::NO_CONTENT.into_response();
                if let Ok(value) =
                    HeaderValue::from_str(&path_methods.into_iter().collect::<Vec<_>>().join(","))
                {
                    response
                        .headers_mut()
                        .insert("access-control-allow-methods", value);
                }
                response
            }
            None => match &self.inner.not_found {
                Some(handler) => {
                    let result = handler
                        .call(RouteRequest::new(request, path, HashMap::new()))
                        .await;
                    match result {
                        Ok(response) => response,
                        Err(error) => self.handle_error(error)?,
                    }
                }
                None => error_response(&ServiceError::not_found("Not found")),
            },
        };
        if let Some(cors) = &self.inner.cors {
            cors.apply(&request_headers, &mut response);
        }
        Ok(response)
    }

    fn handle_error(&self, error: Error) -> Result<Response<Body>, Error> {
        for handler in &self.inner.exception_handlers {
            if let Some(response) = handler(&error) {
                return Ok(response);
            }
        }
        if let Some(service_error) = error.downcast_ref::<ServiceError>() {
            return Ok(error_response(service_error));
        }
        Err(error)
    }
}

impl tower_service::Service<Request> for Router {
    type Response = Response<Body>;
    type Error = Error;
    type Future = ResponseFuture;

    fn poll_ready(&mut self, _cx: &mut TaskContext<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, request: Request) -> Self::Future {
        Box::pin(self.clone().dispatch(request))
    }
}
