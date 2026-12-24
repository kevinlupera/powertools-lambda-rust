//! `MODULO_RANGE` picks a stable, exact share of ids.

use powertools_feature_flags::{Features, evaluate_feature};
use proptest::prelude::*;
use serde_json::json;

proptest! {
    #[test]
    fn modulo_range_matches_its_definition(base in 1_u64..500, start in 0_u64..500, width in 0_u64..500, id in any::<u32>()) {
        let end = start + width;
        let features = Features::parse(&json!({"f": {"default": false, "rules": {"r": {
            "when_match": true,
            "conditions": [{"action": "MODULO_RANGE", "key": "id", "value": {"BASE": base, "START": start, "END": end}}]
        }}}})).unwrap();
        let feature = features.get("f").unwrap();
        let on = evaluate_feature(feature, &json!({"id": id}), jiff::Timestamp::UNIX_EPOCH) == json!(true);
        let rest = u64::from(id) % base;
        prop_assert_eq!(on, start <= rest && rest <= end);
    }
}
