//! Shared building blocks for the community Powertools for AWS Lambda in Rust.
//!
//! This crate holds what every utility needs:
//!
//! - [`ServiceConfig`]: the `POWERTOOLS_*` settings read from the environment.
//! - [`ColdStart`]: tells whether an invocation is the first one in this execution environment.
//! - [`PowertoolsLayer`]: a [tower](https://docs.rs/tower) layer that wraps your handler and opens
//!   a `powertools` tracing span with the invocation context, so loggers, tracers and metrics
//!   can read it.
//! - [`InvocationHook`]: code that utilities run before and after each invocation, registered
//!   with [`PowertoolsLayer::with_hook`].
//!
//! Most users should depend on the `powertools-lambda` crate instead of this one.

mod cold_start;
mod config;
mod hooks;
mod jmespath;
mod layer;
mod targets;
pub mod xray;

pub use cold_start::ColdStart;
pub use config::{DEFAULT_SERVICE_NAME, ServiceConfig};
pub use hooks::{Invocation, InvocationHook};
pub use jmespath::{KeyPath, KeyPathError};
pub use layer::{POWERTOOLS_SPAN_NAME, PowertoolsFuture, PowertoolsLayer, PowertoolsService};
pub use targets::{LIBRARY_TARGETS, TRACER_EVENT_TARGET, is_library_target};
