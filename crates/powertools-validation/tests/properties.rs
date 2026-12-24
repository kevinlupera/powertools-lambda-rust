//! Values built from the schema's own rules always pass, and breaking a rule always fails.

use powertools_validation::Schema;
use proptest::prelude::*;
use serde_json::json;

proptest! {
    #[test]
    fn valid_orders_pass_and_negative_amounts_fail(id in 1_u32..1_000_000, cents in 1_u32..10_000_000) {
        let schema = Schema::new(&json!({
            "type": "object", "required": ["order_id", "amount"],
            "properties": {"order_id": {"type": "string", "pattern": "^o-[0-9]+$"},
                           "amount": {"type": "number", "exclusiveMinimum": 0}}
        })).unwrap();
        let amount = f64::from(cents) / 100.0;
        let valid = json!({"order_id": format!("o-{id}"), "amount": amount});
        let passed = schema.validate(&valid).is_ok();
        prop_assert!(passed);
        let error = schema.validate(&json!({"order_id": format!("o-{id}"), "amount": -amount})).unwrap_err();
        prop_assert_eq!(error.rule.as_str(), "exclusiveMinimum");
        prop_assert_eq!(error.path.clone(), vec!["amount".to_string()]);
    }
}
