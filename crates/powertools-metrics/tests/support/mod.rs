//! Helpers shared by the metrics integration tests.

use std::io;
use std::sync::{Arc, Mutex};

use jiff::Timestamp;
use powertools_metrics::Metrics;
use serde_json::Value;

/// Collects what the metrics write.
#[derive(Clone, Default)]
pub struct Buffer(Arc<Mutex<Vec<u8>>>);

impl Buffer {
    /// Every EMF document written so far.
    pub fn documents(&self) -> Vec<Value> {
        let bytes = self.0.lock().map(|b| b.clone()).unwrap_or_default();
        String::from_utf8_lossy(&bytes)
            .lines()
            .map(|line| serde_json::from_str(line).unwrap_or(Value::Null))
            .collect()
    }
}

impl io::Write for Buffer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .map_err(|_| io::Error::other("poisoned"))?
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// 2026-12-23T04:30:00Z.
pub fn fixed_clock() -> Timestamp {
    Timestamp::from_second(1_798_000_200).unwrap_or(Timestamp::UNIX_EPOCH)
}

/// Metrics for namespace `ServerlessAirline` and service `booking`, writing to a buffer.
pub fn metrics() -> (Metrics, Buffer) {
    metrics_with(|key| match key {
        "POWERTOOLS_METRICS_NAMESPACE" => Some("ServerlessAirline".into()),
        "POWERTOOLS_SERVICE_NAME" => Some("booking".into()),
        _ => None,
    })
}

/// Metrics built from `lookup`, writing to a buffer.
pub fn metrics_with(lookup: impl Fn(&str) -> Option<String>) -> (Metrics, Buffer) {
    let buffer = Buffer::default();
    let Ok(metrics) = Metrics::from_lookup(lookup) else {
        unreachable!("test configuration is valid");
    };
    let metrics = metrics.with_writer(buffer.clone()).with_clock(fixed_clock);
    (metrics, buffer)
}
