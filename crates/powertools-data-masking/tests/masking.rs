//! Behavior checked against Powertools for AWS Lambda (Python) 3.42 data masking.

use std::sync::{Arc, Mutex, PoisonError};

use powertools_data_masking::{
    DataMasking, DataMaskingError, Decrypted, EncryptionContext, EncryptionProvider, Mask,
    MaskingRules,
};
use serde_json::{Value, json};

fn customer() -> Value {
    json!({
        "id": 1,
        "name": "John Doe",
        "age": 30,
        "email": "johndoe@example.com",
        "address": {"street": "123 Main St", "city": "Anytown", "zip": "12345"},
        "company_address": {"street": "456 ACME Ave", "city": "Anytown"},
        "other_address": [
            {"street": "1 Low St", "postcode": 10000},
            {"street": "2 High St", "postcode": 67890}
        ],
        "cards": [{"number": "4111 1111 1111 1111"}, {"number": "5500-0000-0000-0004"}],
        "nested": {"deep": {"password": "s3cret", "list": [{"password": "x"}]}},
        "nickname": null
    })
}

#[test]
fn erases_fields_like_the_powertools_docs() {
    let erased = DataMasking::new()
        .erase_fields(&customer(), &["email", "address.street", "company_address"])
        .unwrap();
    assert_eq!(erased["email"], "*****");
    assert_eq!(
        erased["address"],
        json!({"street": "*****", "city": "Anytown", "zip": "12345"})
    );
    assert_eq!(erased["company_address"], "*****");
    assert_eq!(erased["name"], "John Doe");
}

#[test]
fn erases_everything_without_fields() {
    let masker = DataMasking::new();
    assert_eq!(masker.erase(&customer()).unwrap(), json!("*****"));
    assert_eq!(
        masker.erase(&json!([1, 2, 3])).unwrap(),
        json!(["*****", "*****", "*****"])
    );
    assert_eq!(
        masker.erase_with(&json!("4111"), &Mask::dynamic()).unwrap(),
        json!("****")
    );
}

#[test]
fn selects_with_the_jsonpath_subset() {
    let masker = DataMasking::new();
    let data = customer();
    let cases = [
        ("cards[*].number", "/cards/1/number"),
        ("cards[-1].number", "/cards/1/number"),
        ("$.cards[0].number", "/cards/0/number"),
        ("nested..password", "/nested/deep/list/0/password"),
        ("$.other_address[?(@.postcode > 12000)]", "/other_address/1"),
        ("['address']['zip']", "/address/zip"),
    ];
    for (field, pointer) in cases {
        let erased = masker.erase_fields(&data, &[field]).unwrap();
        assert_eq!(erased.pointer(pointer), Some(&json!("*****")), "{field}");
    }
    let only_last = masker.erase_fields(&data, &["cards[-1].number"]).unwrap();
    assert_eq!(only_last["cards"][0]["number"], "4111 1111 1111 1111");
    let low = masker
        .erase_fields(&data, &["other_address[?(@.postcode > 12000)].street"])
        .unwrap();
    assert_eq!(low["other_address"][0]["street"], "1 Low St");
    assert_eq!(low["other_address"][1]["street"], "*****");
    let every_password = masker.erase_fields(&data, &["$..password"]).unwrap();
    assert_eq!(every_password["nested"]["deep"]["password"], "*****");
    assert_eq!(
        every_password["nested"]["deep"]["list"][0]["password"],
        "*****"
    );
}

#[test]
fn applies_masking_rules_like_the_powertools_docs() {
    let rules = MaskingRules::new()
        .rule("email", Mask::regex("(.)(.*)(@.*)", r"\1****\3").unwrap())
        .unwrap()
        .rule("age", Mask::dynamic())
        .unwrap()
        .rule("address.zip", Mask::custom("xxx"))
        .unwrap()
        .rule("address.street", Mask::dynamic())
        .unwrap()
        .rule("cards[*].number", Mask::dynamic())
        .unwrap()
        .rule("nickname", Mask::dynamic())
        .unwrap();
    let masked = DataMasking::new().erase_rules(&customer(), &rules).unwrap();
    assert_eq!(masked["email"], "j****@example.com");
    assert_eq!(masked["age"], "**");
    assert_eq!(masked["address"]["zip"], "xxx");
    assert_eq!(masked["address"]["street"], "*** **** **");
    assert_eq!(masked["cards"][0]["number"], "**** **** **** ****");
    assert_eq!(masked["cards"][1]["number"], "****-****-****-****");
    assert_eq!(
        masked["nickname"],
        Value::Null,
        "rules leave null values alone"
    );
}

#[test]
fn missing_fields_fail_unless_told_otherwise() {
    let data = customer();
    let error = DataMasking::new()
        .erase_fields(&data, &["address.country"])
        .unwrap_err();
    assert!(matches!(error, DataMaskingError::FieldNotFound { .. }));
    insta::assert_snapshot!(error.to_string(), @"Field or expression address.country not found");

    let lenient = DataMasking::new().raise_on_missing_field(false);
    let erased = lenient
        .erase_fields(&data, &["address.country", "email"])
        .unwrap();
    assert_eq!(erased["email"], "*****");
}

#[test]
fn rejects_what_it_cannot_traverse_or_parse() {
    let masker = DataMasking::new();
    assert!(matches!(
        masker.erase_fields(&json!("text"), &["a"]),
        Err(DataMaskingError::UnsupportedType(_))
    ));
    assert!(matches!(
        masker.erase_fields(&customer(), &["a..", "b"]),
        Err(DataMaskingError::InvalidExpression { .. })
    ));
    assert!(matches!(
        Mask::regex("(", "x"),
        Err(DataMaskingError::InvalidRegex(_))
    ));
}

/// Reverses the bytes and keeps the context: enough to check what `DataMasking` does around a
/// provider.
#[derive(Clone, Default)]
struct FakeProvider {
    stored: Arc<Mutex<EncryptionContext>>,
}

impl EncryptionProvider for FakeProvider {
    fn encrypt(
        &self,
        mut plaintext: Vec<u8>,
        context: &EncryptionContext,
    ) -> impl Future<Output = Result<Vec<u8>, DataMaskingError>> + Send {
        let mut stored = context.clone();
        stored.insert("aws-crypto-public-key".into(), "added-by-the-sdk".into());
        *self.stored.lock().unwrap_or_else(PoisonError::into_inner) = stored;
        plaintext.reverse();
        std::future::ready(Ok(plaintext))
    }

    fn decrypt(
        &self,
        mut ciphertext: Vec<u8>,
    ) -> impl Future<Output = Result<Decrypted, DataMaskingError>> + Send {
        ciphertext.reverse();
        std::future::ready(Ok(Decrypted {
            plaintext: ciphertext,
            context: self
                .stored
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone(),
        }))
    }
}

#[tokio::test]
async fn encrypts_and_checks_the_context() {
    let masker = DataMasking::new().with_provider(FakeProvider::default());
    let context = [("tenant_id", "t-1"), ("data_type", "customer")];
    let ciphertext = masker.encrypt(&customer(), &context).await.unwrap();
    assert_ne!(ciphertext, customer().to_string());

    let decrypted = masker.decrypt(&ciphertext, &context).await.unwrap();
    assert_eq!(decrypted, customer());

    let wrong = masker.decrypt(&ciphertext, &[("tenant_id", "t-2")]).await;
    assert!(matches!(wrong, Err(DataMaskingError::ContextMismatch)));

    let not_base64 = masker.decrypt("%%%", &context).await;
    assert!(matches!(not_base64, Err(DataMaskingError::DecryptValue(_))));
}
