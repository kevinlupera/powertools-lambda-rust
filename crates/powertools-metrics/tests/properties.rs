//! Property tests: whatever metrics a handler records, every EMF document stays within the
//! CloudWatch limits and no value is lost or duplicated.

mod support;

use powertools_metrics::{MAX_METRICS, MAX_VALUES_PER_METRIC, Unit};
use proptest::prelude::*;
use support::metrics;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn documents_respect_limits_and_keep_every_value(
        adds in prop::collection::vec((0_usize..150, -1.0e9_f64..1.0e9), 0..400),
    ) {
        let (metrics, buffer) = metrics();
        for (index, value) in &adds {
            metrics.add_metric(&format!("M{index}"), *value, Unit::Count).unwrap();
        }
        metrics.flush().unwrap();

        let mut written = 0_usize;
        for document in buffer.documents() {
            let definitions = document["_aws"]["CloudWatchMetrics"][0]["Metrics"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            prop_assert!(!definitions.is_empty());
            prop_assert!(definitions.len() <= MAX_METRICS);
            for definition in definitions {
                let name = definition["Name"].as_str().unwrap_or_default().to_string();
                let values = document[&name].as_array().cloned().unwrap_or_default();
                prop_assert!(!values.is_empty(), "metric {} has no values", name);
                prop_assert!(values.len() <= MAX_VALUES_PER_METRIC);
                written += values.len();
            }
        }
        prop_assert_eq!(written, adds.len());
    }
}
