use powertools_common::TRACER_EVENT_TARGET;
use serde_json::Value;

/// A value X-Ray can index as an annotation: text, a number or a boolean.
#[derive(Debug, Clone, PartialEq)]
pub enum AnnotationValue {
    /// Text.
    Text(String),
    /// Integer.
    Integer(i64),
    /// Decimal number.
    Number(f64),
    /// Boolean.
    Bool(bool),
}

impl From<&str> for AnnotationValue {
    fn from(value: &str) -> Self {
        Self::Text(value.to_string())
    }
}
impl From<String> for AnnotationValue {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}
impl From<i64> for AnnotationValue {
    fn from(value: i64) -> Self {
        Self::Integer(value)
    }
}
impl From<i32> for AnnotationValue {
    fn from(value: i32) -> Self {
        Self::Integer(i64::from(value))
    }
}
impl From<u32> for AnnotationValue {
    fn from(value: u32) -> Self {
        Self::Integer(i64::from(value))
    }
}
impl From<f64> for AnnotationValue {
    fn from(value: f64) -> Self {
        Self::Number(value)
    }
}
impl From<bool> for AnnotationValue {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

/// Adds an annotation (indexed, searchable in X-Ray) to the innermost traced span, like
/// Powertools' `tracer.put_annotation`. Keys may only contain letters, digits and underscores;
/// other keys are dropped. Does nothing outside an invocation or when tracing is off.
///
/// ```
/// powertools_tracer::put_annotation("PaymentId", "ch_123");
/// powertools_tracer::put_annotation("Attempts", 2);
/// ```
pub fn put_annotation(key: &str, value: impl Into<AnnotationValue>) {
    match value.into() {
        AnnotationValue::Text(v) => {
            tracing::info!(target: TRACER_EVENT_TARGET, kind = "annotation", key, value = v.as_str());
        }
        AnnotationValue::Integer(v) => {
            tracing::info!(target: TRACER_EVENT_TARGET, kind = "annotation", key, value = v);
        }
        AnnotationValue::Number(v) => {
            tracing::info!(target: TRACER_EVENT_TARGET, kind = "annotation", key, value = v);
        }
        AnnotationValue::Bool(v) => {
            tracing::info!(target: TRACER_EVENT_TARGET, kind = "annotation", key, value = v);
        }
    }
}

/// Adds metadata (not indexed, any JSON value) to the innermost traced span, under the service
/// name as namespace, like Powertools' `tracer.put_metadata`. Does nothing outside an
/// invocation or when tracing is off.
///
/// ```
/// powertools_tracer::put_metadata("payment_response", serde_json::json!({"status": "ok"}));
/// ```
pub fn put_metadata(key: &str, value: impl Into<Value>) {
    let json = value.into().to_string();
    tracing::info!(target: TRACER_EVENT_TARGET, kind = "metadata", key, value = json.as_str());
}
