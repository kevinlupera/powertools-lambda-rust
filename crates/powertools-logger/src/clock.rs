use time::OffsetDateTime;

/// Source of the `timestamp` written on every log line.
///
/// Production code uses [`SystemClock`]. Tests can pass a fixed clock so the output is
/// always the same.
pub trait Clock: Send + Sync + 'static {
    /// Current time. Any offset is accepted; the logger writes it in UTC.
    fn now(&self) -> OffsetDateTime;
}

/// [`Clock`] that reads the system time.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }
}

impl<F> Clock for F
where
    F: Fn() -> OffsetDateTime + Send + Sync + 'static,
{
    fn now(&self) -> OffsetDateTime {
        self()
    }
}

/// Formats `time` as RFC 3339 in UTC with milliseconds, like `2026-12-23T04:30:00.123Z`,
/// the format Powertools uses.
pub(crate) fn format_timestamp(time: OffsetDateTime) -> String {
    let utc = time.to_offset(time::UtcOffset::UTC);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        utc.year(),
        u8::from(utc.month()),
        utc.day(),
        utc.hour(),
        utc.minute(),
        utc.second(),
        utc.millisecond()
    )
}

#[cfg(test)]
mod tests {
    use time::{Duration, UtcOffset};

    use super::*;

    #[test]
    fn formats_utc_with_milliseconds() {
        let time = OffsetDateTime::UNIX_EPOCH + Duration::milliseconds(1_766_464_200_123);
        assert_eq!(format_timestamp(time), "2025-12-23T04:30:00.123Z");
    }

    #[test]
    fn converts_other_offsets_to_utc() {
        let Ok(offset) = UtcOffset::from_hms(-5, 0, 0) else {
            unreachable!("-05:00 is a valid offset");
        };
        let local = OffsetDateTime::UNIX_EPOCH.to_offset(offset);
        assert_eq!(format_timestamp(local), "1970-01-01T00:00:00.000Z");
    }
}
