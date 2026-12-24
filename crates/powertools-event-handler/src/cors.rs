use std::collections::BTreeSet;

use lambda_http::Body;
use lambda_http::http::header::HeaderValue;
use lambda_http::http::{HeaderMap, Response};

/// Headers Powertools always allows.
const REQUIRED_HEADERS: [&str; 5] = [
    "Authorization",
    "Content-Type",
    "X-Amz-Date",
    "X-Api-Key",
    "X-Amz-Security-Token",
];

/// CORS for every route, like Powertools' `CORSConfig`.
///
/// ```
/// use powertools_event_handler::CorsConfig;
///
/// let cors = CorsConfig::new()
///     .allow_origin("https://www.example.com")
///     .extra_origins(["https://admin.example.com"])
///     .max_age(300);
/// ```
#[derive(Debug, Clone)]
pub struct CorsConfig {
    allow_origin: String,
    extra_origins: Vec<String>,
    allow_headers: BTreeSet<String>,
    expose_headers: Vec<String>,
    max_age: Option<u32>,
    allow_credentials: bool,
}

impl Default for CorsConfig {
    fn default() -> Self {
        Self {
            allow_origin: "*".into(),
            extra_origins: Vec::new(),
            allow_headers: REQUIRED_HEADERS.iter().map(|h| (*h).to_string()).collect(),
            expose_headers: Vec::new(),
            max_age: None,
            allow_credentials: false,
        }
    }
}

impl CorsConfig {
    /// Any origin (`*`) and the headers Powertools always allows.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The allowed origin, `*` by default.
    #[must_use]
    pub fn allow_origin(mut self, origin: impl Into<String>) -> Self {
        self.allow_origin = origin.into();
        self
    }

    /// More allowed origins; the request's `Origin` is echoed when it is one of them.
    #[must_use]
    pub fn extra_origins<I, S>(mut self, origins: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.extra_origins
            .extend(origins.into_iter().map(Into::into));
        self
    }

    /// Headers allowed on top of the required ones.
    #[must_use]
    pub fn allow_headers<I, S>(mut self, headers: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.allow_headers
            .extend(headers.into_iter().map(Into::into));
        self
    }

    /// Response headers the browser may read.
    #[must_use]
    pub fn expose_headers<I, S>(mut self, headers: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.expose_headers
            .extend(headers.into_iter().map(Into::into));
        self
    }

    /// How long, in seconds, a browser may cache a preflight answer.
    #[must_use]
    pub fn max_age(mut self, seconds: u32) -> Self {
        self.max_age = Some(seconds);
        self
    }

    /// Sends `Access-Control-Allow-Credentials: true`.
    #[must_use]
    pub fn allow_credentials(mut self, allow: bool) -> Self {
        self.allow_credentials = allow;
        self
    }

    /// The `Access-Control-Allow-Origin` value for a request from `origin`, if allowed.
    fn origin_for(&self, origin: Option<&str>) -> Option<String> {
        if self.allow_origin == "*" {
            return Some("*".into());
        }
        let origin = origin?;
        (origin == self.allow_origin || self.extra_origins.iter().any(|o| o == origin))
            .then(|| origin.to_string())
    }

    /// Adds the CORS headers to `response` for a request with `request_headers`.
    pub(crate) fn apply(&self, request_headers: &HeaderMap, response: &mut Response<Body>) {
        let origin = request_headers.get("origin").and_then(|v| v.to_str().ok());
        let Some(allowed) = self.origin_for(origin) else {
            return;
        };
        let headers = response.headers_mut();
        let mut set = |name: &'static str, value: String| {
            if let Ok(value) = HeaderValue::from_str(&value) {
                headers.insert(name, value);
            }
        };
        set("access-control-allow-origin", allowed);
        set(
            "access-control-allow-headers",
            self.allow_headers
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join(","),
        );
        if !self.expose_headers.is_empty() {
            set(
                "access-control-expose-headers",
                self.expose_headers.join(","),
            );
        }
        if let Some(max_age) = self.max_age {
            set("access-control-max-age", max_age.to_string());
        }
        if self.allow_credentials {
            set("access-control-allow-credentials", "true".into());
        }
    }
}
