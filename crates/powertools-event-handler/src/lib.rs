//! REST routing for AWS Lambda functions written in Rust, with the behavior of the Powertools
//! for AWS Lambda event handler: one [`Router`] for API Gateway REST and HTTP APIs,
//! Application Load Balancer and Lambda Function URLs.
//!
//! - Path parameters (`/todos/<todo_id>`), query strings, headers and JSON bodies through
//!   [`RouteRequest`].
//! - Responses from [`Json`], `serde_json::Value`, text, a status, or any
//!   `http::Response<Body>` ([`IntoResponse`]).
//! - [`ServiceError`] for 4xx and 5xx answers with Powertools' error body, exception handlers,
//!   a custom not-found handler, CORS with preflight, and prefix stripping.
//!
//! Built on `lambda_http`, which turns every event source into an `http::Request` and the
//! response back into the format that source expects.
//!
//! Not there yet: OpenAPI and data validation, compression, binary media types, route-level
//! middlewares and other event sources (VPC Lattice, Bedrock agents, AppSync).

mod cors;
mod error;
mod request;
mod response;
mod router;

pub use cors::CorsConfig;
pub use error::ServiceError;
pub use lambda_http::http::{Method, StatusCode};
pub use lambda_http::{Body, Request, Response};
pub use request::RouteRequest;
pub use response::{IntoResponse, Json};
pub use router::{Handler, Router};
