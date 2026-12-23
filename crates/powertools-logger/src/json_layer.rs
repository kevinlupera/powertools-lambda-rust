use std::io::{self, Write};

use chrono::SecondsFormat;
use serde_json::{Map, Value};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::Context;
use tracing_subscriber::registry::LookupSpan;

use crate::clock::{Clock, SystemClock};
use crate::visitor::JsonVisitor;

/// Spans created by the Lambda runtime itself. Their fields repeat what the `powertools`
/// span already carries, so the logger leaves them out.
pub const IGNORED_SPANS: &[&str] = &["Lambda runtime invoke", "worker"];

/// Keys the logger always writes itself. A field with one of these names on a log event or
/// a span is dropped, so it can't hide the real value.
pub const RESERVED_KEYS: &[&str] = &["level", "location", "message", "timestamp", "service"];

/// Fields recorded on a span, kept in the span's extensions until the span closes.
#[derive(Default)]
struct SpanFields(Map<String, Value>);

/// A [`Layer`] that writes each event as one JSON line in the Powertools format.
///
/// Most users should call [`Logger::init`](crate::Logger::init) instead of building this
/// layer by hand. Build it directly to send the output somewhere else, to fix the clock in
/// tests, or to combine it with other layers.
///
/// ```
/// use powertools_logger::PowertoolsJsonLayer;
/// use tracing_subscriber::prelude::*;
///
/// let layer = PowertoolsJsonLayer::new("orders").with_writer(std::io::stderr);
/// let subscriber = tracing_subscriber::registry().with(layer);
/// tracing::subscriber::with_default(subscriber, || {
///     tracing::info!(order_id = 7, "order received");
/// });
/// ```
#[derive(Debug, Clone)]
pub struct PowertoolsJsonLayer<W = fn() -> io::Stdout, C = SystemClock> {
    service: String,
    make_writer: W,
    clock: C,
}

impl PowertoolsJsonLayer {
    /// Creates a layer that writes to standard output, where Lambda collects logs.
    #[must_use]
    pub fn new(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
            make_writer: io::stdout,
            clock: SystemClock,
        }
    }
}

impl<W, C> PowertoolsJsonLayer<W, C> {
    /// Sends the output to `make_writer` instead of standard output.
    #[must_use]
    pub fn with_writer<W2>(self, make_writer: W2) -> PowertoolsJsonLayer<W2, C>
    where
        W2: for<'w> MakeWriter<'w> + 'static,
    {
        PowertoolsJsonLayer {
            service: self.service,
            make_writer,
            clock: self.clock,
        }
    }

    /// Takes the `timestamp` from `clock` instead of the system time.
    #[must_use]
    pub fn with_clock<C2: Clock>(self, clock: C2) -> PowertoolsJsonLayer<W, C2> {
        PowertoolsJsonLayer {
            service: self.service,
            make_writer: self.make_writer,
            clock,
        }
    }

    /// The value written in the `service` key.
    #[must_use]
    pub fn service(&self) -> &str {
        &self.service
    }
}

impl<S, W, C> Layer<S> for PowertoolsJsonLayer<W, C>
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    W: for<'w> MakeWriter<'w> + 'static,
    C: Clock,
{
    fn on_new_span(&self, attrs: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(id) else { return };
        if IGNORED_SPANS.contains(&span.name()) {
            return;
        }
        let mut fields = SpanFields::default();
        attrs.record(&mut JsonVisitor::new(&mut fields.0));
        span.extensions_mut().insert(fields);
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(id) else { return };
        let mut extensions = span.extensions_mut();
        if let Some(fields) = extensions.get_mut::<SpanFields>() {
            values.record(&mut JsonVisitor::new(&mut fields.0));
        }
    }

    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        let metadata = event.metadata();

        let mut event_fields = Map::new();
        event.record(&mut JsonVisitor::new(&mut event_fields));
        let message = event_fields
            .remove("message")
            .unwrap_or_else(|| Value::from(""));

        let location = format!(
            "{}:{}",
            metadata.module_path().unwrap_or_else(|| metadata.target()),
            metadata.line().unwrap_or(0)
        );

        let mut line = Map::new();
        line.insert("level".into(), Value::from(metadata.level().as_str()));
        line.insert("location".into(), Value::from(location));
        line.insert("message".into(), message);
        line.insert(
            "timestamp".into(),
            Value::from(
                self.clock
                    .now()
                    .to_rfc3339_opts(SecondsFormat::Millis, true),
            ),
        );
        line.insert("service".into(), Value::from(self.service.as_str()));

        if let Some(scope) = ctx.event_scope(event) {
            for span in scope.from_root() {
                if let Some(fields) = span.extensions().get::<SpanFields>() {
                    merge(&mut line, &fields.0);
                }
            }
        }
        merge(&mut line, &event_fields);

        let Ok(mut bytes) = serde_json::to_vec(&Value::Object(line)) else {
            return;
        };
        bytes.push(b'\n');
        // A logger has nowhere to report its own write errors, so they are ignored.
        let _ = self.make_writer.make_writer_for(metadata).write_all(&bytes);
    }
}

fn merge(line: &mut Map<String, Value>, fields: &Map<String, Value>) {
    for (key, value) in fields {
        if !RESERVED_KEYS.contains(&key.as_str()) {
            line.insert(key.clone(), value.clone());
        }
    }
}
