//! `DynamoDbStore` against a real DynamoDB API. Skipped unless
//! `POWERTOOLS_IDEMPOTENCY_DYNAMODB_TABLE` is set; point `AWS_ENDPOINT_URL` at an emulator such
//! as Floci or DynamoDB Local to run it without AWS. The test creates the table if it is
//! missing.
#![cfg(feature = "dynamodb")]

use std::sync::atomic::{AtomicUsize, Ordering};

use aws_sdk_dynamodb::Client;
use aws_sdk_dynamodb::types::{
    AttributeDefinition, AttributeValue, BillingMode, KeySchemaElement, KeyType,
    ScalarAttributeType,
};
use powertools_idempotency::{
    DynamoDbStore, Idempotency, IdempotencyConfig, IdempotencyError, RunError,
};
use serde_json::{Value, json};

async fn client() -> Option<(Client, String)> {
    let table = std::env::var("POWERTOOLS_IDEMPOTENCY_DYNAMODB_TABLE").ok()?;
    let config = aws_config::load_defaults(aws_config::BehaviorVersion::latest()).await;
    Some((Client::new(&config), table))
}

type TestResult = Result<(), Box<dyn std::error::Error>>;

async fn ensure_table(client: &Client, table: &str, keys: &[(&str, KeyType)]) -> TestResult {
    if client
        .describe_table()
        .table_name(table)
        .send()
        .await
        .is_ok()
    {
        return Ok(());
    }
    let mut request = client
        .create_table()
        .table_name(table)
        .billing_mode(BillingMode::PayPerRequest);
    for (name, kind) in keys {
        request = request
            .attribute_definitions(
                AttributeDefinition::builder()
                    .attribute_name(*name)
                    .attribute_type(ScalarAttributeType::S)
                    .build()?,
            )
            .key_schema(
                KeySchemaElement::builder()
                    .attribute_name(*name)
                    .key_type(kind.clone())
                    .build()?,
            );
    }
    request.send().await?;
    Ok(())
}

fn config() -> IdempotencyConfig {
    let config = IdempotencyConfig::new()
        .with_event_key_jmespath("order_id")
        .and_then(|c| c.with_payload_validation_jmespath("amount"));
    let Ok(config) = config else {
        unreachable!("the test expressions are valid");
    };
    config
}

async fn charge(
    idempotency: &Idempotency<DynamoDbStore>,
    event: &Value,
    calls: &AtomicUsize,
    fail: bool,
) -> Result<Value, RunError<String>> {
    idempotency
        .run(event, None, || async {
            let n = calls.fetch_add(1, Ordering::Relaxed);
            if fail {
                Err("declined".to_string())
            } else {
                Ok(json!({"order": event["order_id"], "run": n}))
            }
        })
        .await
}

#[tokio::test]
async fn records_follow_the_powertools_layout() {
    let Some((client, table)) = client().await else {
        return;
    };
    ensure_table(&client, &table, &[("id", KeyType::Hash)])
        .await
        .unwrap();
    let order_id = format!("o-{}", std::process::id());
    let idempotency = Idempotency::from_lookup(
        DynamoDbStore::builder(client.clone(), &table).build(),
        |key| (key == "AWS_LAMBDA_FUNCTION_NAME").then(|| "orders".to_string()),
    )
    .with_config(config());
    let calls = AtomicUsize::new(0);
    let event = json!({"order_id": order_id, "amount": 10});

    let first = charge(&idempotency, &event, &calls, false).await.unwrap();
    let second = charge(&idempotency, &event, &calls, false).await.unwrap();
    assert_eq!(first, second);
    assert_eq!(calls.load(Ordering::Relaxed), 1);

    let key = idempotency.key_for(&event).unwrap().unwrap();
    let item = client
        .get_item()
        .table_name(&table)
        .key("id", AttributeValue::S(key.clone()))
        .send()
        .await
        .unwrap()
        .item
        .unwrap();
    assert_eq!(item["status"].as_s().unwrap(), "COMPLETED");
    assert!(item["expiration"].as_n().is_ok());
    assert!(item["validation"].as_s().is_ok());
    assert_eq!(
        serde_json::from_str::<Value>(item["data"].as_s().unwrap()).unwrap(),
        first
    );

    let changed = json!({"order_id": order_id, "amount": 99});
    let result = charge(&idempotency, &changed, &calls, false).await;
    assert!(matches!(
        result,
        Err(RunError::Idempotency(IdempotencyError::Validation { .. }))
    ));

    let failing = json!({"order_id": format!("{order_id}-fail"), "amount": 1});
    assert!(charge(&idempotency, &failing, &calls, true).await.is_err());
    let failed_key = idempotency.key_for(&failing).unwrap().unwrap();
    let gone = client
        .get_item()
        .table_name(&table)
        .key("id", AttributeValue::S(failed_key))
        .send()
        .await
        .unwrap();
    assert_eq!(gone.item, None);
}

#[tokio::test]
async fn composite_keys_put_the_idempotency_key_in_the_sort_key() {
    let Some((client, table)) = client().await else {
        return;
    };
    let table = format!("{table}-composite");
    ensure_table(
        &client,
        &table,
        &[("pk", KeyType::Hash), ("sk", KeyType::Range)],
    )
    .await
    .unwrap();
    let store = DynamoDbStore::builder(client.clone(), &table)
        .key_attr("pk")
        .sort_key_attr("sk")
        .static_pk_value("idempotency#orders")
        .build();
    let idempotency = Idempotency::new(store).with_config(config());
    let calls = AtomicUsize::new(0);
    let event = json!({"order_id": format!("c-{}", std::process::id()), "amount": 5});
    charge(&idempotency, &event, &calls, false).await.unwrap();
    charge(&idempotency, &event, &calls, false).await.unwrap();
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    let key = idempotency.key_for(&event).unwrap().unwrap();
    let item = client
        .get_item()
        .table_name(&table)
        .key("pk", AttributeValue::S("idempotency#orders".into()))
        .key("sk", AttributeValue::S(key))
        .send()
        .await
        .unwrap()
        .item;
    assert_eq!(
        item.and_then(|i| i.get("status").and_then(|s| s.as_s().ok().cloned())),
        Some("COMPLETED".to_string())
    );
}

#[tokio::test]
async fn the_conditional_write_blocks_duplicates_until_the_deadline_passes() {
    let Some((client, table)) = client().await else {
        return;
    };
    ensure_table(&client, &table, &[("id", KeyType::Hash)])
        .await
        .unwrap();
    let idempotency = Idempotency::new(DynamoDbStore::builder(client.clone(), &table).build())
        .with_config(config());
    let event = json!({"order_id": format!("l-{}", std::process::id()), "amount": 3});
    let key = idempotency.key_for(&event).unwrap().unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    let lock = |deadline_ms: u128| {
        client
            .put_item()
            .table_name(&table)
            .item("id", AttributeValue::S(key.clone()))
            .item("status", AttributeValue::S("INPROGRESS".into()))
            .item(
                "expiration",
                AttributeValue::N((now.as_secs() + 3600).to_string()),
            )
            .item(
                "in_progress_expiration",
                AttributeValue::N(deadline_ms.to_string()),
            )
            .item(
                "validation",
                AttributeValue::S(powertools_idempotency::hash_payload(&json!(3))),
            )
            .send()
    };
    let calls = AtomicUsize::new(0);

    lock(now.as_millis() + 60_000).await.unwrap();
    let result = charge(&idempotency, &event, &calls, false).await;
    assert!(matches!(
        result,
        Err(RunError::Idempotency(
            IdempotencyError::AlreadyInProgress { .. }
        ))
    ));
    assert_eq!(calls.load(Ordering::Relaxed), 0);

    lock(now.as_millis() - 1_000).await.unwrap();
    charge(&idempotency, &event, &calls, false).await.unwrap();
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}
