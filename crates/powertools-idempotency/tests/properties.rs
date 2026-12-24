//! Property tests for key hashing and the JMESPath subset.

use powertools_idempotency::{KeyPath, hash_payload, python_json};
use proptest::prelude::*;
use serde_json::{Map, Value};

fn json_value() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        (-1_000_000_i32..1_000_000).prop_map(|i| Value::from(f64::from(i) / 8.0)),
        ".{0,12}".prop_map(Value::from),
    ];
    leaf.prop_recursive(3, 24, 4, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..4).prop_map(Value::Array),
            prop::collection::btree_map("[a-z]{1,4}", inner, 0..4)
                .prop_map(|m| Value::Object(m.into_iter().collect::<Map<_, _>>())),
        ]
    })
}

proptest! {
    /// Python-style JSON is still JSON and reads back to the same value.
    #[test]
    fn python_json_round_trips(value in json_value()) {
        let text = python_json(&value);
        let back: Value = serde_json::from_str(&text).unwrap();
        prop_assert_eq!(back, value);
    }

    /// Key order never changes the hash.
    #[test]
    fn hash_ignores_key_order(pairs in prop::collection::btree_map("[a-z]{1,6}", any::<i32>(), 1..6)) {
        let forward: Map<String, Value> = pairs.iter().map(|(k, v)| (k.clone(), Value::from(*v))).collect();
        let backward: Map<String, Value> = pairs.iter().rev().map(|(k, v)| (k.clone(), Value::from(*v))).collect();
        prop_assert_eq!(hash_payload(&Value::Object(forward)), hash_payload(&Value::Object(backward)));
    }

    /// A field path finds the value it names.
    #[test]
    fn field_paths_find_their_value(a in "[a-z_][a-z0-9_]{0,6}", b in "[a-z_][a-z0-9_]{0,6}", v in any::<i64>()) {
        let event = serde_json::json!({ a.clone(): { b.clone(): v } });
        let path = KeyPath::parse(&format!("{a}.{b}")).unwrap();
        prop_assert_eq!(path.search(&event), Value::from(v));
    }

    /// The parser never panics.
    #[test]
    fn parser_never_panics(text in ".{0,40}") {
        let _ = KeyPath::parse(&text);
    }
}
