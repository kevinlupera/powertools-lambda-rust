use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context as TaskContext, Poll, ready};

use lambda_runtime::LambdaEvent;
use pin_project_lite::pin_project;
use tower_layer::Layer;
use tower_service::Service;

use crate::ColdStart;
use crate::hooks::{Invocation, InvocationHook};
use crate::xray::root_trace_id;

type Hooks = Arc<[Arc<dyn InvocationHook>]>;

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
#[derive(Clone, Default)]
pub struct PowertoolsLayer {
    cold_start: ColdStart,
    hooks: Vec<Arc<dyn InvocationHook>>,
}

impl fmt::Debug for PowertoolsLayer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PowertoolsLayer")
            .field("cold_start", &self.cold_start)
            .field("hooks", &self.hooks.len())
            .finish()
    }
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
        Self {
            cold_start,
            hooks: Vec::new(),
        }
    }

    /// Runs `hook` around every invocation, in the order hooks were added. This is how
    /// utilities such as metrics plug in.
    #[must_use]
    pub fn with_hook(mut self, hook: impl InvocationHook) -> Self {
        self.hooks.push(Arc::new(hook));
        self
    }
}

impl<S> Layer<S> for PowertoolsLayer {
    type Service = PowertoolsService<S>;

    fn layer(&self, inner: S) -> Self::Service {
        PowertoolsService {
            inner,
            cold_start: self.cold_start.clone(),
            hooks: self.hooks.clone().into(),
        }
    }
}

/// The service produced by [`PowertoolsLayer`].
#[derive(Clone)]
pub struct PowertoolsService<S> {
    inner: S,
    cold_start: ColdStart,
    hooks: Hooks,
}

impl<S: fmt::Debug> fmt::Debug for PowertoolsService<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PowertoolsService")
            .field("inner", &self.inner)
            .field("cold_start", &self.cold_start)
            .field("hooks", &self.hooks.len())
            .finish()
    }
}

impl<S, T> Service<LambdaEvent<T>> for PowertoolsService<S>
where
    S: Service<LambdaEvent<T>>,
    S::Error: fmt::Debug,
{
    type Response = S::Response;
    type Error = S::Error;
    type Future = PowertoolsFuture<S::Future>;

    fn poll_ready(&mut self, cx: &mut TaskContext<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(cx)
    }

    fn call(&mut self, event: LambdaEvent<T>) -> Self::Future {
        let cold_start = self.cold_start.take();
        let ctx = &event.context;
        let span = invocation_span(ctx, cold_start);
        let mut invocation = Invocation::new(
            cold_start,
            ctx.env_config.function_name.clone(),
            ctx.request_id.clone(),
            ctx.invoked_function_arn.clone(),
        );
        if let Some(header) = &ctx.xray_trace_id {
            invocation = invocation.with_xray_trace_header(header.clone());
        }
        {
            let _entered = span.enter();
            for hook in self.hooks.iter() {
                hook.on_start(&invocation);
            }
        }
        let inner = {
            let _entered = span.enter();
            self.inner.call(event)
        };
        PowertoolsFuture {
            inner,
            span,
            hooks: Arc::clone(&self.hooks),
            invocation: Some(invocation),
        }
    }
}

pin_project! {
    /// Future returned by [`PowertoolsService`]: runs the handler inside the `powertools`
    /// span, then the `on_end` hooks.
    pub struct PowertoolsFuture<F> {
        #[pin]
        inner: F,
        span: tracing::Span,
        hooks: Hooks,
        invocation: Option<Invocation>,
    }
}

impl<F, R, E> Future for PowertoolsFuture<F>
where
    F: Future<Output = Result<R, E>>,
    E: fmt::Debug,
{
    type Output = F::Output;

    fn poll(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<Self::Output> {
        let this = self.project();
        let _entered = this.span.enter();
        let output = ready!(this.inner.poll(cx));
        if let Some(invocation) = this.invocation.take() {
            if let Err(error) = &output {
                let message = format!("{error:?}");
                for hook in this.hooks.iter() {
                    hook.on_error(&invocation, &message);
                }
            }
            for hook in this.hooks.iter() {
                hook.on_end(&invocation);
            }
        }
        Poll::Ready(output)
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

    #[derive(Default)]
    struct Recorder(std::sync::Mutex<Vec<String>>);

    impl InvocationHook for Recorder {
        fn on_start(&self, invocation: &Invocation) {
            if let Ok(mut events) = self.0.lock() {
                events.push(format!("start cold={}", invocation.cold_start));
            }
        }

        fn on_error(&self, invocation: &Invocation, error: &str) {
            if let Ok(mut events) = self.0.lock() {
                events.push(format!("error {} {error}", invocation.request_id));
            }
        }

        fn on_end(&self, invocation: &Invocation) {
            if let Ok(mut events) = self.0.lock() {
                events.push(format!("end {}", invocation.request_id));
            }
        }
    }

    #[tokio::test]
    async fn hooks_run_around_every_invocation_even_on_error() {
        let recorder = std::sync::Arc::new(Recorder::default());
        let layer = PowertoolsLayer::new().with_hook(std::sync::Arc::clone(&recorder));
        let mut service = layer.layer(service_fn(|event: LambdaEvent<u8>| async move {
            if event.payload == 0 {
                Err("boom")
            } else {
                Ok(event.payload)
            }
        }));
        for (payload, request_id) in [(1_u8, "a"), (0, "b")] {
            let mut ctx = lambda_runtime::Context::default();
            ctx.request_id = request_id.into();
            let _ = service.call(LambdaEvent::new(payload, ctx)).await;
        }
        let events = recorder.0.lock().map(|e| e.clone()).unwrap_or_default();
        assert_eq!(
            events,
            vec![
                "start cold=true",
                "end a",
                "start cold=false",
                "error b \"boom\"",
                "end b"
            ]
        );
    }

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
