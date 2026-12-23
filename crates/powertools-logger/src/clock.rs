use jiff::Timestamp;

/// Source of the `timestamp` written on every log line.
///
/// Production code uses [`SystemClock`]. Tests can pass a fixed clock so the output is
/// always the same.
pub trait Clock: Send + Sync + 'static {
    /// Current instant.
    fn now(&self) -> Timestamp;
}

/// [`Clock`] that reads the system time.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }
}

impl<F> Clock for F
where
    F: Fn() -> Timestamp + Send + Sync + 'static,
{
    fn now(&self) -> Timestamp {
        self()
    }
}

/// Formats `time` as RFC 3339 in UTC with milliseconds, like `2026-12-23T04:30:00.123Z`,
/// the format Powertools uses.
pub(crate) fn format_timestamp(time: Timestamp) -> String {
    format!("{time:.3}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_utc_with_milliseconds() {
        let time = Timestamp::from_millisecond(1_766_464_200_123).unwrap_or(Timestamp::UNIX_EPOCH);
        assert_eq!(format_timestamp(time), "2025-12-23T04:30:00.123Z");
    }

    #[test]
    fn whole_seconds_keep_three_decimals() {
        assert_eq!(
            format_timestamp(Timestamp::UNIX_EPOCH),
            "1970-01-01T00:00:00.000Z"
        );
    }

    #[test]
    fn sub_millisecond_digits_are_dropped() {
        let time = Timestamp::new(1, 999_999_999).unwrap_or(Timestamp::UNIX_EPOCH);
        assert_eq!(format_timestamp(time), "1970-01-01T00:00:01.999Z");
    }
}
