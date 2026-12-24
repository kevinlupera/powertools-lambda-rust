use std::sync::Arc;

use powertools_common::{POWERTOOLS_SPAN_NAME, TRACER_EVENT_TARGET, is_library_target};
use serde_json::{Map, Value, json};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;
use tracing_subscriber::registry::LookupSpan;

use crate::ids::new_id;
use crate::tracer::Shared;

/// Prefix of span fields that become X-Ray annotations: `annotation.order_id = %id`.
pub const ANNOTATION_PREFIX: &str = "annotation.";
/// Prefix of span fields that become X-Ray metadata: `metadata.payload = ?payload`.
pub const METADATA_PREFIX: &str = "metadata.";
/// Name of the subsegment for the whole invocation, like Powertools' `## lambda_handler`.
pub const HANDLER_SUBSEGMENT: &str = "## handler";

/// What the layer keeps about a span until it closes.
struct SpanData {
    id: String,
    name: String,
    start: f64,
    request_id: String,
    parent_id: Option<String>,
    is_handler: bool,
    annotations: Map<String, Value>,
    metadata: Map<String, Value>,
}

/// The `tracing-subscriber` layer created by [`Tracer::layer`](crate::Tracer::layer).
pub struct XRayLayer {
    shared: Arc<Shared>,
}

impl std::fmt::Debug for XRayLayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("XRayLayer").finish_non_exhaustive()
    }
}

impl XRayLayer {
    pub(crate) fn new(shared: Arc<Shared>) -> Self {
        Self { shared }
    }
}

/// Valid annotation keys are letters, digits and underscores.
fn valid_annotation_key(key: &str) -> bool {
    !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Collects span fields: the Powertools span's invocation fields and the user's annotations and
/// metadata.
#[derive(Default)]
struct FieldVisitor {
    request_id: Option<String>,
    cold_start: Option<bool>,
    annotations: Map<String, Value>,
    metadata: Map<String, Value>,
    kind: Option<String>,
    key: Option<String>,
    value: Option<Value>,
}

impl FieldVisitor {
    fn put(&mut self, field: &Field, value: Value) {
        let name = field.name();
        if let Some(key) = name.strip_prefix(ANNOTATION_PREFIX) {
            if valid_annotation_key(key) && !value.is_object() && !value.is_array() {
                self.annotations.insert(key.to_string(), value);
            }
        } else if let Some(key) = name.strip_prefix(METADATA_PREFIX) {
            self.metadata.insert(key.to_string(), value);
        } else {
            match name {
                "function_request_id" => self.request_id = value.as_str().map(str::to_string),
                "cold_start" => self.cold_start = value.as_bool(),
                "kind" => self.kind = value.as_str().map(str::to_string),
                "key" => self.key = value.as_str().map(str::to_string),
                "value" => self.value = Some(value),
                _ => {}
            }
        }
    }
}

impl Visit for FieldVisitor {
    fn record_f64(&mut self, field: &Field, value: f64) {
        if let Some(number) = serde_json::Number::from_f64(value) {
            self.put(field, Value::Number(number));
        }
    }
    fn record_i64(&mut self, field: &Field, value: i64) {
        self.put(field, Value::from(value));
    }
    fn record_u64(&mut self, field: &Field, value: u64) {
        self.put(field, Value::from(value));
    }
    fn record_bool(&mut self, field: &Field, value: bool) {
        self.put(field, Value::from(value));
    }
    fn record_str(&mut self, field: &Field, value: &str) {
        // Metadata recorded through `put_metadata` arrives as JSON text.
        let parsed = if field.name() == "value" || field.name().starts_with(METADATA_PREFIX) {
            serde_json::from_str(value).unwrap_or_else(|_| Value::from(value))
        } else {
            Value::from(value)
        };
        self.put(field, parsed);
    }
    fn record_error(&mut self, field: &Field, value: &(dyn std::error::Error + 'static)) {
        self.put(field, Value::from(value.to_string()));
    }
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.put(field, Value::from(format!("{value:?}")));
    }
}

impl<S> Layer<S> for XRayLayer
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_new_span(&self, attrs: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(id) else { return };
        let mut fields = FieldVisitor::default();
        attrs.record(&mut fields);

        let data = if span.name() == POWERTOOLS_SPAN_NAME {
            let Some(request_id) = fields.request_id else {
                return;
            };
            let mut annotations = Map::new();
            annotations.insert(
                "ColdStart".into(),
                Value::from(fields.cold_start.unwrap_or(false)),
            );
            if let Some(service) = &self.shared.service {
                annotations.insert("Service".into(), Value::from(service.as_str()));
            }
            SpanData {
                id: new_id(),
                name: HANDLER_SUBSEGMENT.to_string(),
                start: (self.shared.clock)(),
                request_id,
                parent_id: None,
                is_handler: true,
                annotations,
                metadata: Map::new(),
            }
        } else {
            if is_library_target(span.metadata().target()) {
                return;
            }
            // Attach to the nearest ancestor that is a subsegment; outside an invocation,
            // there is none and the span is not traced.
            let Some((parent_id, request_id)) = span.scope().skip(1).find_map(|ancestor| {
                ancestor
                    .extensions()
                    .get::<SpanData>()
                    .map(|data| (data.id.clone(), data.request_id.clone()))
            }) else {
                return;
            };
            SpanData {
                id: new_id(),
                name: format!("## {}", span.name()),
                start: (self.shared.clock)(),
                request_id,
                parent_id: Some(parent_id),
                is_handler: false,
                annotations: fields.annotations,
                metadata: fields.metadata,
            }
        };
        span.extensions_mut().insert(data);
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(id) else { return };
        let mut fields = FieldVisitor::default();
        values.record(&mut fields);
        if let Some(data) = span.extensions_mut().get_mut::<SpanData>() {
            data.annotations.extend(fields.annotations);
            data.metadata.extend(fields.metadata);
        }
    }

    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        if event.metadata().target() != TRACER_EVENT_TARGET {
            return;
        }
        let mut fields = FieldVisitor::default();
        event.record(&mut fields);
        let (Some(kind), Some(key), Some(value)) = (fields.kind, fields.key, fields.value) else {
            return;
        };
        let Some(scope) = ctx.event_scope(event) else {
            return;
        };
        // The innermost span that is a subsegment receives it.
        for span in scope {
            let mut extensions = span.extensions_mut();
            if let Some(data) = extensions.get_mut::<SpanData>() {
                if kind == "annotation" {
                    if valid_annotation_key(&key) && !value.is_object() && !value.is_array() {
                        data.annotations.insert(key, value);
                    }
                } else {
                    data.metadata.insert(key, value);
                }
                return;
            }
        }
    }

    fn on_close(&self, id: Id, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(&id) else { return };
        let Some(data) = span.extensions_mut().remove::<SpanData>() else {
            return;
        };
        let end = (self.shared.clock)();
        let (context, error) = {
            let mut invocations = self.shared.invocations();
            let state = if data.is_handler {
                invocations.remove(&data.request_id)
            } else {
                invocations
                    .get(&data.request_id)
                    .map(|state| crate::tracer::InvocationState {
                        context: state.context.clone(),
                        error: None,
                    })
            };
            match state {
                Some(state) => (state.context, state.error),
                None => (None, None),
            }
        };
        let Some(context) = context else { return };

        let mut document = Map::new();
        document.insert("name".into(), Value::from(data.name));
        document.insert("id".into(), Value::from(data.id));
        document.insert("trace_id".into(), Value::from(context.trace_id));
        document.insert(
            "parent_id".into(),
            Value::from(data.parent_id.unwrap_or(context.parent_id)),
        );
        document.insert("type".into(), Value::from("subsegment"));
        document.insert("start_time".into(), json!(data.start));
        document.insert("end_time".into(), json!(end));
        if !data.annotations.is_empty() {
            document.insert("annotations".into(), Value::Object(data.annotations));
        }
        let mut metadata = data.metadata;
        if let Some(error) = &error {
            document.insert("fault".into(), Value::from(true));
            document.insert(
                "cause".into(),
                json!({"exceptions": [{"id": new_id(), "message": error, "type": "HandlerError"}]}),
            );
            if self.shared.capture_error {
                metadata.insert("handler error".into(), Value::from(error.as_str()));
            }
        }
        if !metadata.is_empty() {
            let namespace = self
                .shared
                .service
                .clone()
                .unwrap_or_else(|| "default".into());
            document.insert("metadata".into(), json!({ namespace: metadata }));
        }
        self.shared.emitter.emit(&Value::Object(document));
    }
}
