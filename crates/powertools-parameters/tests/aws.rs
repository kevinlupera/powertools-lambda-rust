//! The AWS sources against a real API. Skipped unless `POWERTOOLS_PARAMETERS_AWS_TESTS=1`; point
//! `AWS_ENDPOINT_URL` at an emulator such as Floci to run them without AWS. Each test creates
//! what it reads.
#![cfg(all(feature = "ssm", feature = "secrets", feature = "dynamodb"))]

use aws_sdk_dynamodb::types::{
    AttributeDefinition, AttributeValue, BillingMode, KeySchemaElement, KeyType,
    ScalarAttributeType,
};
use aws_sdk_ssm::types::ParameterType;
use powertools_parameters::{
    DynamoDbStore, GetOptions, ParametersError, Provider, SecretsStore, SsmStore,
};

async fn config() -> Option<aws_config::SdkConfig> {
    (std::env::var("POWERTOOLS_PARAMETERS_AWS_TESTS").as_deref() == Ok("1")).then_some(())?;
    Some(aws_config::load_defaults(aws_config::BehaviorVersion::latest()).await)
}

fn suffix() -> String {
    std::process::id().to_string()
}

#[tokio::test]
async fn ssm_parameters_and_paths() {
    let Some(config) = config().await else { return };
    let client = aws_sdk_ssm::Client::new(&config);
    let base = format!("/powertools-test-{}", suffix());
    for (name, value, kind) in [
        ("db/host", "db.internal", ParameterType::String),
        ("db/password", "s3cret", ParameterType::SecureString),
        ("db/replica/host", "replica.internal", ParameterType::String),
    ] {
        client
            .put_parameter()
            .name(format!("{base}/{name}"))
            .value(value)
            .r#type(kind)
            .overwrite(true)
            .send()
            .await
            .unwrap();
    }
    let ssm = Provider::from_lookup(SsmStore::new(client), |_| None);
    assert_eq!(
        ssm.get(&format!("{base}/db/host")).await.unwrap(),
        "db.internal"
    );
    let password = ssm
        .get_with(
            &format!("{base}/db/password"),
            &GetOptions::new().decrypt(true),
        )
        .await
        .unwrap();
    assert_eq!(password, "s3cret");
    let flat = ssm.get_multiple(&format!("{base}/db")).await.unwrap();
    assert_eq!(flat.get("host").map(String::as_str), Some("db.internal"));
    assert!(!flat.contains_key("replica/host"));
    let all = ssm
        .get_multiple_with(
            &format!("{base}/db"),
            &GetOptions::new().recursive(true).decrypt(true),
        )
        .await
        .unwrap();
    assert_eq!(
        all.get("replica/host").map(String::as_str),
        Some("replica.internal")
    );
    let missing = ssm.get(&format!("{base}/nope")).await;
    assert!(matches!(missing, Err(ParametersError::NotFound { .. })));
}

#[tokio::test]
async fn secrets_manager_secrets() {
    let Some(config) = config().await else { return };
    let client = aws_sdk_secretsmanager::Client::new(&config);
    let name = format!("powertools-test-{}", suffix());
    client
        .create_secret()
        .name(&name)
        .secret_string(r#"{"api_key": "abc123"}"#)
        .send()
        .await
        .unwrap();
    let secrets = Provider::from_lookup(SecretsStore::new(client), |_| None);
    let value: serde_json::Value = secrets.get_json(&name).await.unwrap();
    assert_eq!(value["api_key"], "abc123");
    let missing = secrets.get("powertools-test-missing").await;
    assert!(matches!(missing, Err(ParametersError::NotFound { .. })));
}

#[tokio::test]
async fn dynamodb_parameter_table() {
    let Some(config) = config().await else { return };
    let client = aws_sdk_dynamodb::Client::new(&config);
    let table = format!("powertools-params-{}", suffix());
    let mut create = client
        .create_table()
        .table_name(&table)
        .billing_mode(BillingMode::PayPerRequest);
    for (attr, kind) in [("id", KeyType::Hash), ("sk", KeyType::Range)] {
        create = create
            .attribute_definitions(
                AttributeDefinition::builder()
                    .attribute_name(attr)
                    .attribute_type(ScalarAttributeType::S)
                    .build()
                    .unwrap(),
            )
            .key_schema(
                KeySchemaElement::builder()
                    .attribute_name(attr)
                    .key_type(kind)
                    .build()
                    .unwrap(),
            );
    }
    create.send().await.unwrap();
    for (id, sk, value) in [
        ("config", "a", "1"),
        ("config", "b", "2"),
        ("single", "x", "solo"),
    ] {
        client
            .put_item()
            .table_name(&table)
            .item("id", AttributeValue::S(id.into()))
            .item("sk", AttributeValue::S(sk.into()))
            .item("value", AttributeValue::S(value.into()))
            .send()
            .await
            .unwrap();
    }
    let params = Provider::from_lookup(DynamoDbStore::new(client, &table), |_| None);
    let many = params.get_multiple("config").await.unwrap();
    assert_eq!(many.len(), 2);
    assert_eq!(many["b"], "2");
}
