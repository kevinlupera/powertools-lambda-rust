//! Helpers shared by the integration tests.

use std::io;
use std::sync::{Arc, Mutex};

use chrono::{DateTime, TimeZone, Utc};
use powertools_logger::{LevelFilter, PowertoolsJsonLayer};
use serde_json::Value;
use tracing_subscriber::Layer as _;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::SubscriberExt as _;

/// Collects everything the logger writes, so a test can read it back.
#[derive(Clone, Default)]
pub struct Buffer(Arc<Mutex<Vec<u8>>>);

impl Buffer {
    pub fn lines(&self) -> Vec<Value> {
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

impl<'a> MakeWriter<'a> for Buffer {
    type Writer = Self;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

pub fn fixed_clock() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 23, 4, 30, 0)
        .single()
        .unwrap_or_default()
}

/// Runs `f` with the Powertools logger installed and returns the JSON lines it wrote.
pub fn capture(level: LevelFilter, f: impl FnOnce()) -> Vec<Value> {
    let buffer = Buffer::default();
    let layer = PowertoolsJsonLayer::new("orders")
        .with_writer(buffer.clone())
        .with_clock(fixed_clock)
        .with_filter(level);
    let subscriber = tracing_subscriber::registry().with(layer);
    tracing::subscriber::with_default(subscriber, f);
    buffer.lines()
}
