//! Property tests: whatever text and fields a handler logs, the output stays one valid JSON
//! line with every core key, and the values come back unchanged.

mod support;

use powertools_logger::LevelFilter;
use proptest::prelude::*;
use support::capture;

const CORE_KEYS: [&str; 5] = ["level", "location", "message", "timestamp", "service"];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn any_message_and_field_produce_one_valid_line(
        message in any::<String>(),
        value in any::<String>(),
        number in any::<i64>(),
    ) {
        let lines = capture(LevelFilter::INFO, || {
            tracing::info!(customer = %value, count = number, "{}", message);
        });

        prop_assert_eq!(lines.len(), 1, "exactly one line per event");
        let line = &lines[0];
        prop_assert!(line.is_object(), "each line is a JSON object");
        for key in CORE_KEYS {
            prop_assert!(line.get(key).is_some(), "missing core key {}", key);
        }
        prop_assert_eq!(line["message"].as_str(), Some(message.as_str()));
        prop_assert_eq!(line["customer"].as_str(), Some(value.as_str()));
        prop_assert_eq!(line["count"].as_i64(), Some(number));
        prop_assert_eq!(line["service"].as_str(), Some("orders"));
    }

    #[test]
    fn field_names_never_override_core_keys(
        key_index in 0..CORE_KEYS.len(),
        spoof in "[a-z]{1,12}",
    ) {
        let lines = capture(LevelFilter::INFO, || match CORE_KEYS[key_index] {
            "level" => tracing::info!(level = %spoof, "x"),
            "location" => tracing::info!(location = %spoof, "x"),
            "timestamp" => tracing::info!(timestamp = %spoof, "x"),
            "service" => tracing::info!(service = %spoof, "x"),
            _ => tracing::info!(message = %spoof),
        });
        prop_assert_eq!(lines.len(), 1);
        prop_assert_eq!(lines[0]["level"].as_str(), Some("INFO"));
        prop_assert_eq!(lines[0]["service"].as_str(), Some("orders"));
        prop_assert_eq!(lines[0]["timestamp"].as_str(), Some("2026-12-23T04:30:00.000Z"));
    }
}
