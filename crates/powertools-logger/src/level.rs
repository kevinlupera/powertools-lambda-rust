use tracing_subscriber::filter::LevelFilter;

/// Parses a log level the way Powertools and Lambda name them.
///
/// Accepts `TRACE`, `DEBUG`, `INFO`, `WARN`, `WARNING`, `ERROR`, `CRITICAL`, `FATAL` and
/// `OFF`, in any letter case. `CRITICAL` and `FATAL` map to `ERROR`, because `tracing` has
/// no higher level. Returns `None` for anything else.
///
/// ```
/// use powertools_logger::{parse_level, LevelFilter};
///
/// assert_eq!(parse_level("warning"), Some(LevelFilter::WARN));
/// assert_eq!(parse_level("verbose"), None);
/// ```
#[must_use]
pub fn parse_level(value: &str) -> Option<LevelFilter> {
    match value.trim().to_ascii_uppercase().as_str() {
        "TRACE" => Some(LevelFilter::TRACE),
        "DEBUG" => Some(LevelFilter::DEBUG),
        "INFO" => Some(LevelFilter::INFO),
        "WARN" | "WARNING" => Some(LevelFilter::WARN),
        "ERROR" | "CRITICAL" | "FATAL" => Some(LevelFilter::ERROR),
        "OFF" => Some(LevelFilter::OFF),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_python_and_lambda_names() {
        assert_eq!(parse_level("critical"), Some(LevelFilter::ERROR));
        assert_eq!(parse_level(" Debug "), Some(LevelFilter::DEBUG));
        assert_eq!(parse_level("FATAL"), Some(LevelFilter::ERROR));
    }
}
