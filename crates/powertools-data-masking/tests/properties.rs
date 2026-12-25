//! Properties that hold for any input.

use powertools_data_masking::{DataMasking, Mask};
use proptest::prelude::*;
use serde_json::{Value, json};

proptest! {
    /// A dynamic mask keeps the length and the separators, and shows nothing else.
    #[test]
    fn dynamic_mask_keeps_shape_only(text in "\\PC{0,40}") {
        let masked = Mask::dynamic().apply(&Value::String(text.clone()));
        let Value::String(masked) = masked else { unreachable!() };
        prop_assert_eq!(masked.chars().count(), text.chars().count());
        for (original, shown) in text.chars().zip(masked.chars()) {
            prop_assert!(shown == '*' || shown == original && "-_. ".contains(original));
        }
    }

    /// Erasing a field never leaves its value anywhere in the output.
    #[test]
    fn erased_values_do_not_leak(secret in "[a-zA-Z0-9]{8,20}") {
        let data = json!({"keep": "visible", "secret": secret.clone(), "list": [{"secret": secret.clone()}]});
        let erased = DataMasking::new().erase_fields(&data, &["$..secret"]).unwrap();
        prop_assert!(!erased.to_string().contains(&secret));
        prop_assert_eq!(&erased["keep"], "visible");
    }
}
