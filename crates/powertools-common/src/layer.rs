use std::task::{Context as TaskContext, Poll};

use lambda_runtime::LambdaEvent;
use tower_layer::Layer;
use tower_service::Service;
use tracing::Instrument;
use tracing::instrument::Instrumented;

use crate::ColdStart;
use crate::xray::root_trace_id;

/// Name of the span that [`PowertoolsLayer`] opens around every invocation.
pub const POWERTOOLS_SPAN_NAME: &str = "powertools";

/// A tower [`Layer`] that wraps a Lambda handler and records the invocation context.
///
/// For every invocation it opens a `powertools` span with these fields, using the same
/// names as Powertools for AWS Lambda (Python):
///
/// `cold_start`, `function_name`, `function_memory_size`, `function_arn`,
/// `function_request_id` and `xray_trace_id` (only when Lambda sends one).
///
/// Everything logged inside the handler belongs to that span, so the Powertools logger
/// adds those fields to every line.
///
/// ```no_run
/// use lambda_runtime::{Error, LambdaEvent, tower::ServiceBuilder};
/// use powertools_common::PowertoolsLayer;
/// use serde_json::Value;
///
/// async fn handler(event: LambdaEvent<Value>) -> Result<Value, Error> {
///     Ok(event.payload)
/// }
///
/// # async fn run() -> Result<(), Error> {
/// let service = ServiceBuilder::new()
///     .layer(PowertoolsLayer::new())
///     .service_fn(handler);
/// lambda_runtime::run(service).await
/// # }
/// ```
#[derive(Debug, Clone, Default)]
pub struct PowertoolsLayer {
    cold_start: ColdStart,
}

impl PowertoolsLayer {
    /// Creates a layer whose first invocation is reported as a cold start.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a layer that shares `cold_start` with other components.
    #[must_use]
    pub fn with_cold_start(cold_start: ColdStart) -> Self {
        Self { cold_start }
    }
}

impl<S> Layer<S> for PowertoolsLayer {
    type Service = PowertoolsService<S>;

    fn layer(&self, inner: S) -> Self::Service {
        PowertoolsService {
            inner,
            cold_start: self.cold_start.clone(),
        }
    }
}

/// The service produced by [`PowertoolsLayer`].
#[derive(Debug, Clone)]
pub struct PowertoolsService<S> {
    inner: S,
    cold_start: ColdStart,
}

impl<S, T> Service<LambdaEvent<T>> for PowertoolsService<S>
where
    S: Service<LambdaEvent<T>>,
{
    type Response = S::Response;
    type Error = S::Error;
    type Future = Instrumented<S::Future>;

    fn poll_ready(&mut self, cx: &mut TaskContext<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(cx)
    }

    fn call(&mut self, event: LambdaEvent<T>) -> Self::Future {
        let span = invocation_span(&event.context, self.cold_start.take());
        self.inner.call(event).instrument(span)
    }
}

fn invocation_span(ctx: &lambda_runtime::Context, cold_start: bool) -> tracing::Span {
    let span = tracing::info_span!(
        "powertools",
        cold_start,
        function_name = %ctx.env_config.function_name,
        function_memory_size = ctx.env_config.memory,
        function_arn = %ctx.invoked_function_arn,
        function_request_id = %ctx.request_id,
        xray_trace_id = tracing::field::Empty,
    );
    if let Some(header) = &ctx.xray_trace_id {
        span.record("xray_trace_id", root_trace_id(header));
    }
    span
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    use lambda_runtime::service_fn;
    use tower_service::Service;

    use super::*;

    #[tokio::test]
    async fn only_the_first_invocation_is_cold() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let cold_start = ColdStart::new();
        let layer = PowertoolsLayer::with_cold_start(cold_start.clone());
        let mut service = layer.layer(service_fn(|event: LambdaEvent<u8>| async move {
            Ok::<_, Infallible>(event.payload)
        }));

        for payload in [1_u8, 2] {
            let event = LambdaEvent::new(payload, lambda_runtime::Context::default());
            let response = service.call(event).await;
            seen.lock().map(|mut v| v.push(response)).ok();
        }

        assert!(
            !cold_start.take(),
            "the layer should have used the cold start"
        );
        let seen = seen.lock().map(|v| v.clone()).unwrap_or_default();
        assert_eq!(seen, vec![Ok(1), Ok(2)]);
    }
}
