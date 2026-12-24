//! Builds Embedded Metric Format documents.

use serde_json::{Map, Value, json};

use crate::unit::{Resolution, Unit};

/// One metric and the values recorded for it before a flush.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MetricEntry {
    pub(crate) name: String,
    pub(crate) unit: Unit,
    pub(crate) resolution: Resolution,
    pub(crate) values: Vec<f64>,
}

/// Builds one EMF document. `dimensions` keeps insertion order and has unique names.
pub(crate) fn document(
    namespace: &str,
    timestamp_ms: i64,
    dimensions: &[(String, String)],
    metrics: &[MetricEntry],
    metadata: &Map<String, Value>,
) -> Value {
    let definitions: Vec<Value> = metrics
        .iter()
        .map(|metric| {
            let mut definition = Map::new();
            definition.insert("Name".into(), Value::from(metric.name.as_str()));
            definition.insert("Unit".into(), Value::from(metric.unit.as_str()));
            if metric.resolution == Resolution::High {
                definition.insert("StorageResolution".into(), Value::from(1));
            }
            Value::Object(definition)
        })
        .collect();
    let dimension_names: Vec<&str> = dimensions.iter().map(|(name, _)| name.as_str()).collect();

    let mut root = Map::new();
    root.insert(
        "_aws".into(),
        json!({
            "Timestamp": timestamp_ms,
            "CloudWatchMetrics": [{
                "Namespace": namespace,
                "Dimensions": [dimension_names],
                "Metrics": definitions,
            }],
        }),
    );
    for (name, value) in dimensions {
        root.insert(name.clone(), Value::from(value.as_str()));
    }
    for (key, value) in metadata {
        if !root.contains_key(key) {
            root.insert(key.clone(), value.clone());
        }
    }
    for metric in metrics {
        let values: Vec<Value> = metric.values.iter().map(|v| Value::from(*v)).collect();
        root.insert(metric.name.clone(), Value::Array(values));
    }
    Value::Object(root)
}
