/// Service name used when `POWERTOOLS_SERVICE_NAME` is not set, the same default as
/// Powertools for AWS Lambda (Python).
pub const DEFAULT_SERVICE_NAME: &str = "service_undefined";

/// Settings shared by every utility, read from `POWERTOOLS_*` environment variables.
///
/// ```
/// use powertools_common::ServiceConfig;
///
/// let config = ServiceConfig::from_lookup(|key| match key {
///     "POWERTOOLS_SERVICE_NAME" => Some("orders".to_string()),
///     _ => None,
/// });
/// assert_eq!(config.service_name, "orders");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceConfig {
    /// Value of `POWERTOOLS_SERVICE_NAME`, or [`DEFAULT_SERVICE_NAME`].
    pub service_name: String,
}

impl ServiceConfig {
    /// Reads the configuration from the process environment.
    #[must_use]
    pub fn from_env() -> Self {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    /// Reads the configuration through `lookup`, which makes it easy to test without
    /// touching the real environment.
    #[must_use]
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Self {
        let service_name = lookup("POWERTOOLS_SERVICE_NAME")
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| DEFAULT_SERVICE_NAME.to_string());
        Self { service_name }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falls_back_to_default_service() {
        let config = ServiceConfig::from_lookup(|_| None);
        assert_eq!(config.service_name, DEFAULT_SERVICE_NAME);
    }

    #[test]
    fn blank_service_name_uses_default() {
        let config = ServiceConfig::from_lookup(|_| Some("   ".to_string()));
        assert_eq!(config.service_name, DEFAULT_SERVICE_NAME);
    }
}
