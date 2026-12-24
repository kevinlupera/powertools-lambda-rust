use std::sync::Arc;

/// What a utility needs to know about the current invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Invocation {
    /// `true` for the first invocation in this execution environment.
    pub cold_start: bool,
    /// Name of the Lambda function.
    pub function_name: String,
    /// AWS request id of this invocation.
    pub request_id: String,
    /// ARN used to invoke the function.
    pub function_arn: String,
    /// The raw X-Ray trace header (`Root=...;Parent=...;Sampled=...`), when Lambda sends one.
    pub xray_trace_header: Option<String>,
}

impl Invocation {
    /// Builds an invocation description, mostly useful in tests.
    #[must_use]
    pub fn new(
        cold_start: bool,
        function_name: impl Into<String>,
        request_id: impl Into<String>,
        function_arn: impl Into<String>,
    ) -> Self {
        Self {
            cold_start,
            function_name: function_name.into(),
            request_id: request_id.into(),
            function_arn: function_arn.into(),
            xray_trace_header: None,
        }
    }

    /// Sets the raw X-Ray trace header.
    #[must_use]
    pub fn with_xray_trace_header(mut self, header: impl Into<String>) -> Self {
        self.xray_trace_header = Some(header.into());
        self
    }
}

/// Code that runs around every invocation, registered with
/// [`PowertoolsLayer::with_hook`](crate::PowertoolsLayer::with_hook).
///
/// Utilities use it for work that must happen once per invocation, like emitting the cold
/// start metric before the handler and flushing metrics after it. `on_end` runs whether the
/// handler succeeded or failed. Hooks must not panic.
pub trait InvocationHook: Send + Sync + 'static {
    /// Runs before the handler, inside the `powertools` span.
    fn on_start(&self, _invocation: &Invocation) {}

    /// Runs when the handler returns an error, before [`on_end`](Self::on_end). `error` is the
    /// error's `Debug` text.
    fn on_error(&self, _invocation: &Invocation, _error: &str) {}

    /// Runs after the handler returns, inside the `powertools` span.
    fn on_end(&self, _invocation: &Invocation) {}
}

impl<T: InvocationHook> InvocationHook for Arc<T> {
    fn on_start(&self, invocation: &Invocation) {
        (**self).on_start(invocation);
    }

    fn on_error(&self, invocation: &Invocation, error: &str) {
        (**self).on_error(invocation, error);
    }

    fn on_end(&self, invocation: &Invocation) {
        (**self).on_end(invocation);
    }
}
