/// Crates that are infrastructure, not the function's own code: the logger keeps their logs at
/// WARN by default and the tracer does not turn their spans into subsegments. These are the runtime, HTTP, TLS and AWS SDK crates a Lambda
/// function pulls in; their DEBUG output is noise in the function's logs. Each entry matches
/// targets that start with it, so `aws_sdk` covers every `aws_sdk_*` crate.
pub const LIBRARY_TARGETS: &[&str] = &[
    "lambda_runtime",
    "hyper",
    "h2",
    "tower",
    "tokio",
    "mio",
    "want",
    "rustls",
    "reqwest",
    "aws_smithy",
    "aws_config",
    "aws_sdk",
    "aws_sigv4",
    "aws_credential_types",
    "aws_runtime",
];

/// Target of the events that `powertools-tracer` uses to attach annotations and metadata to
/// the current subsegment. The logger never writes these events.
pub const TRACER_EVENT_TARGET: &str = "powertools::tracer";

/// Whether `target` (a module path) belongs to one of the [`LIBRARY_TARGETS`].
///
/// ```
/// use powertools_common::is_library_target;
///
/// assert!(is_library_target("hyper_util::client::legacy::pool"));
/// assert!(!is_library_target("my_function::orders"));
/// ```
#[must_use]
pub fn is_library_target(target: &str) -> bool {
    LIBRARY_TARGETS
        .iter()
        .any(|prefix| target.starts_with(prefix))
}
