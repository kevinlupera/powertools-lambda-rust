use powertools_common::ServiceConfig;
use tracing_subscriber::filter::{Filtered, LevelFilter, Targets};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::{SubscriberInitExt, TryInitError};
use tracing_subscriber::{Layer, Registry};

use crate::json_layer::PowertoolsJsonLayer;
use crate::level::parse_level;

/// Errors returned by [`Logger::init`].
#[derive(Debug, thiserror::Error)]
pub enum LoggerError {
    /// Another global `tracing` subscriber was already installed.
    #[error("a global tracing subscriber is already installed")]
    AlreadyInitialized(#[from] TryInitError),
}

/// Crates whose logs are kept at [`Logger::library_level`] (WARN by default), however verbose
/// the function's own level is. These are the runtime, HTTP, TLS and AWS SDK crates a Lambda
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

/// Builder for the Powertools JSON logger.
///
/// ```
/// use powertools_logger::{LevelFilter, Logger};
///
/// let logger = Logger::from_lookup(|key| match key {
///     "POWERTOOLS_SERVICE_NAME" => Some("orders".into()),
///     "POWERTOOLS_LOG_LEVEL" => Some("debug".into()),
///     _ => None,
/// });
/// assert_eq!(logger.service(), "orders");
/// assert_eq!(logger.level(), LevelFilter::DEBUG);
/// ```
#[derive(Debug, Clone)]
pub struct Logger {
    service: String,
    level: LevelFilter,
    library_level: LevelFilter,
}

impl Logger {
    /// Reads the service name and level from the environment.
    ///
    /// The level comes from `POWERTOOLS_LOG_LEVEL`, then `AWS_LAMBDA_LOG_LEVEL` (set by
    /// Lambda's advanced logging controls), then defaults to `INFO`. Unknown values are
    /// skipped.
    #[must_use]
    pub fn from_env() -> Self {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    /// Same as [`from_env`](Self::from_env), but reads values through `lookup`.
    #[must_use]
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Self {
        let level = ["POWERTOOLS_LOG_LEVEL", "AWS_LAMBDA_LOG_LEVEL"]
            .into_iter()
            .find_map(|key| lookup(key).as_deref().and_then(parse_level))
            .unwrap_or(LevelFilter::INFO);
        let service = ServiceConfig::from_lookup(lookup).service_name;
        Self {
            service,
            level,
            library_level: LevelFilter::WARN,
        }
    }

    /// Overrides the `service` key.
    #[must_use]
    pub fn with_service(mut self, service: impl Into<String>) -> Self {
        self.service = service.into();
        self
    }

    /// Overrides the minimum level.
    #[must_use]
    pub fn with_level(mut self, level: LevelFilter) -> Self {
        self.level = level;
        self
    }

    /// Sets the most verbose level kept for the crates in [`LIBRARY_TARGETS`]. Defaults to
    /// `WARN`. It never makes them more verbose than [`level`](Self::level).
    #[must_use]
    pub fn with_library_level(mut self, level: LevelFilter) -> Self {
        self.library_level = level;
        self
    }

    /// The value written in the `service` key.
    #[must_use]
    pub fn service(&self) -> &str {
        &self.service
    }

    /// The minimum level that is written.
    #[must_use]
    pub fn level(&self) -> LevelFilter {
        self.level
    }

    /// The most verbose level kept for the crates in [`LIBRARY_TARGETS`].
    #[must_use]
    pub fn library_level(&self) -> LevelFilter {
        self.library_level
    }

    /// The filter the logger applies: the function's level for its own code, and the stricter
    /// of that and [`library_level`](Self::library_level) for [`LIBRARY_TARGETS`].
    #[must_use]
    pub fn filter(&self) -> Targets {
        let library = self.level.min(self.library_level);
        LIBRARY_TARGETS.iter().fold(
            Targets::new().with_default(self.level),
            |targets, target| targets.with_target(*target, library),
        )
    }

    /// Returns the logger as a filtered layer, to combine it with other layers.
    #[must_use]
    pub fn into_layer<S>(self) -> Filtered<PowertoolsJsonLayer, Targets, S>
    where
        S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>,
    {
        let filter = self.filter();
        PowertoolsJsonLayer::new(self.service).with_filter(filter)
    }

    /// Installs the logger as the global `tracing` subscriber.
    ///
    /// Call it once, at the start of `main`.
    ///
    /// # Errors
    ///
    /// Returns [`LoggerError::AlreadyInitialized`] if a global subscriber is already set.
    pub fn init(self) -> Result<(), LoggerError> {
        tracing_subscriber::registry()
            .with(self.into_layer::<Registry>())
            .try_init()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn powertools_level_wins_over_lambda_level() {
        let logger = Logger::from_lookup(|key| match key {
            "POWERTOOLS_LOG_LEVEL" => Some("ERROR".into()),
            "AWS_LAMBDA_LOG_LEVEL" => Some("DEBUG".into()),
            _ => None,
        });
        assert_eq!(logger.level(), LevelFilter::ERROR);
    }

    #[test]
    fn invalid_powertools_level_falls_back_to_lambda_level() {
        let logger = Logger::from_lookup(|key| match key {
            "POWERTOOLS_LOG_LEVEL" => Some("loud".into()),
            "AWS_LAMBDA_LOG_LEVEL" => Some("WARN".into()),
            _ => None,
        });
        assert_eq!(logger.level(), LevelFilter::WARN);
    }

    #[test]
    fn library_level_never_exceeds_function_level() {
        let logger =
            Logger::from_lookup(|_| Some("ERROR".into())).with_library_level(LevelFilter::DEBUG);
        let filter = logger.filter();
        assert!(!filter.would_enable("hyper_util::client", &tracing::Level::WARN));
        assert!(filter.would_enable("hyper_util::client", &tracing::Level::ERROR));
    }

    #[test]
    fn libraries_stay_at_warn_when_function_is_at_debug() {
        let filter = Logger::from_lookup(|_| Some("DEBUG".into())).filter();
        assert!(filter.would_enable("my_function", &tracing::Level::DEBUG));
        assert!(!filter.would_enable("hyper_util::client::pool", &tracing::Level::DEBUG));
        assert!(!filter.would_enable("lambda_runtime::runtime", &tracing::Level::INFO));
        assert!(filter.would_enable("aws_sdk_dynamodb::operation", &tracing::Level::WARN));
    }

    #[test]
    fn defaults_to_info() {
        assert_eq!(Logger::from_lookup(|_| None).level(), LevelFilter::INFO);
    }
}
