//! Behavior of the idempotency flow against the in-memory store.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use lambda_runtime::{Context, Error, LambdaEvent, service_fn};
use powertools_idempotency::{
    DataRecord, Idempotency, IdempotencyConfig, IdempotencyError, IdempotencyLayer, MemoryStore,
    PersistenceStore, RunError, Status, hash_payload,
};
use serde_json::{Value, json};
use tower_service_shim::call;

/// 2026-12-23T04:30:00Z in milliseconds.
const START_MS: u64 = 1_798_000_200_000;

mod tower_service_shim {
    use lambda_runtime::{Error, LambdaEvent};
    use serde_json::Value;

    /// Calls a tower service once.
    pub async fn call<S>(service: &mut S, event: LambdaEvent<Value>) -> Result<Value, Error>
    where
        S: tower_service::Service<LambdaEvent<Value>, Response = Value, Error = Error>,
    {
        std::future::poll_fn(|cx| service.poll_ready(cx)).await?;
        service.call(event).await
    }
}

struct Fixture {
    idempotency: Idempotency<MemoryStore>,
    store: MemoryStore,
    now: Arc<AtomicU64>,
}

fn fixture(config: IdempotencyConfig) -> Fixture {
    let store = MemoryStore::new();
    let now = Arc::new(AtomicU64::new(START_MS));
    let clock = Arc::clone(&now);
    let idempotency = Idempotency::from_lookup(store.clone(), |key| match key {
        "AWS_LAMBDA_FUNCTION_NAME" => Some("orders".into()),
        _ => None,
    })
    .with_config(config)
    .with_clock(move || clock.load(Ordering::Relaxed));
    Fixture {
        idempotency,
        store,
        now,
    }
}

fn order_config() -> IdempotencyConfig {
    let config = IdempotencyConfig::new()
        .with_event_key_jmespath("powertools_json(body).order_id")
        .and_then(|c| c.with_payload_validation_jmespath("powertools_json(body).amount"));
    let Ok(config) = config else {
        unreachable!("the test expressions are valid");
    };
    config
}

fn order(id: &str, amount: f64) -> Value {
    json!({"body": json!({"order_id": id, "amount": amount}).to_string()})
}

async fn charge(
    f: &Fixture,
    event: &Value,
    calls: &AtomicUsize,
    fail: bool,
) -> Result<Value, RunError<String>> {
    f.idempotency
        .run(event, Some(START_MS + 30_000), || async {
            calls.fetch_add(1, Ordering::Relaxed);
            if fail {
                Err("card declined".to_string())
            } else {
                Ok(json!({"charged": event["body"]}))
            }
        })
        .await
}

#[tokio::test]
async fn a_repeated_request_returns_the_stored_response_without_running_again() {
    let f = fixture(order_config());
    let calls = AtomicUsize::new(0);
    let first = charge(&f, &order("o-1", 10.0), &calls, false)
        .await
        .unwrap();
    let second = charge(&f, &order("o-1", 10.0), &calls, false)
        .await
        .unwrap();
    assert_eq!(first, second);
    assert_eq!(calls.load(Ordering::Relaxed), 1);

    let records = f.store.records();
    assert_eq!(records.len(), 1);
    let record = &records[0];
    assert_eq!(
        record.key,
        format!("orders.handler#{}", hash_payload(&json!("o-1")))
    );
    // Python: hashlib.md5(json.dumps("o-1", sort_keys=True).encode()).hexdigest()
    assert_eq!(
        hash_payload(&json!("o-1")),
        "cbcbdb948de16bfe7e49a81f91500ab1"
    );
    assert_eq!(record.status, Status::Completed);
    assert_eq!(record.expiration, START_MS / 1000 + 3600);
    assert_eq!(
        record.validation.as_deref(),
        Some(hash_payload(&json!(10.0)).as_str())
    );
    insta::assert_snapshot!(record.data.clone().unwrap_or_default());
}

#[tokio::test]
async fn different_keys_run_separately() {
    let f = fixture(order_config());
    let calls = AtomicUsize::new(0);
    charge(&f, &order("o-1", 10.0), &calls, false)
        .await
        .unwrap();
    charge(&f, &order("o-2", 10.0), &calls, false)
        .await
        .unwrap();
    assert_eq!(calls.load(Ordering::Relaxed), 2);
}

#[tokio::test]
async fn a_duplicate_while_the_first_runs_is_rejected() {
    let f = fixture(order_config());
    let key = f.idempotency.key_for(&order("o-1", 10.0)).unwrap().unwrap();
    f.store
        .update(&DataRecord {
            key: key.clone(),
            status: Status::InProgress,
            expiration: START_MS / 1000 + 3600,
            in_progress_expiration: Some(START_MS + 10_000),
            data: None,
            validation: Some(hash_payload(&json!(10.0))),
        })
        .await
        .unwrap();
    let calls = AtomicUsize::new(0);
    let result = charge(&f, &order("o-1", 10.0), &calls, false).await;
    assert!(matches!(
        result,
        Err(RunError::Idempotency(IdempotencyError::AlreadyInProgress { key: k })) if k == key
    ));
    assert_eq!(calls.load(Ordering::Relaxed), 0);

    // Past the first invocation's deadline, the lock is abandoned and the request runs.
    f.now.store(START_MS + 10_001, Ordering::Relaxed);
    charge(&f, &order("o-1", 10.0), &calls, false)
        .await
        .unwrap();
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn a_failed_handler_leaves_no_record_so_a_retry_runs() {
    let f = fixture(order_config());
    let calls = AtomicUsize::new(0);
    let result = charge(&f, &order("o-1", 10.0), &calls, true).await;
    assert!(matches!(result, Err(RunError::Handler(ref e)) if e == "card declined"));
    assert_eq!(f.store.records().len(), 0);
    charge(&f, &order("o-1", 10.0), &calls, false)
        .await
        .unwrap();
    assert_eq!(calls.load(Ordering::Relaxed), 2);
}

#[tokio::test]
async fn an_expired_record_runs_again() {
    let f = fixture(order_config().with_expires_after(Duration::from_secs(60)));
    let calls = AtomicUsize::new(0);
    charge(&f, &order("o-1", 10.0), &calls, false)
        .await
        .unwrap();
    f.now.store(START_MS + 61_000, Ordering::Relaxed);
    charge(&f, &order("o-1", 10.0), &calls, false)
        .await
        .unwrap();
    assert_eq!(calls.load(Ordering::Relaxed), 2);
}

#[tokio::test]
async fn a_changed_payload_with_the_same_key_fails_validation() {
    let f = fixture(order_config());
    let calls = AtomicUsize::new(0);
    charge(&f, &order("o-1", 10.0), &calls, false)
        .await
        .unwrap();
    let result = charge(&f, &order("o-1", 99.0), &calls, false).await;
    assert!(matches!(
        result,
        Err(RunError::Idempotency(IdempotencyError::Validation { .. }))
    ));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn a_missing_key_runs_without_idempotency_or_fails_when_asked() {
    let f = fixture(order_config());
    let calls = AtomicUsize::new(0);
    let no_key = json!({"body": "{}"});
    charge(&f, &no_key, &calls, false).await.unwrap();
    charge(&f, &no_key, &calls, false).await.unwrap();
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    assert_eq!(f.store.records().len(), 0);

    let strict = fixture(order_config().with_raise_on_no_idempotency_key(true));
    let result = charge(&strict, &no_key, &calls, false).await;
    assert!(matches!(
        result,
        Err(RunError::Idempotency(IdempotencyError::KeyNotFound { .. }))
    ));
}

#[tokio::test]
async fn disabled_by_environment() {
    let store = MemoryStore::new();
    let idempotency = Idempotency::from_lookup(store.clone(), |key| {
        (key == "POWERTOOLS_IDEMPOTENCY_DISABLED").then(|| "true".to_string())
    });
    let calls = AtomicUsize::new(0);
    for _ in 0..2 {
        let _: Result<Value, RunError<String>> = idempotency
            .run(&json!({"a": 1}), None, || async {
                calls.fetch_add(1, Ordering::Relaxed);
                Ok(json!(1))
            })
            .await;
    }
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    assert_eq!(store.records().len(), 0);
}

#[tokio::test]
async fn key_prefix_and_handler_name_shape_the_key() {
    let f = fixture(IdempotencyConfig::new().with_key_prefix("payments"));
    let key = f.idempotency.key_for(&json!({"b": 2, "a": 1})).unwrap();
    // Python: hashlib.md5(json.dumps({"b": 2, "a": 1}, sort_keys=True).encode()).hexdigest()
    assert_eq!(
        key.as_deref(),
        Some("payments#8aacdb17187e6acf2b175d4aa08d7213")
    );
    let named = fixture(IdempotencyConfig::new())
        .idempotency
        .with_handler_name("refund");
    let key = named.key_for(&json!({"b": 2, "a": 1})).unwrap();
    assert_eq!(
        key.as_deref(),
        Some("orders.refund#8aacdb17187e6acf2b175d4aa08d7213")
    );
}

#[tokio::test]
async fn the_layer_makes_a_whole_handler_idempotent() {
    let f = fixture(
        IdempotencyConfig::new()
            .with_event_key_jmespath("order_id")
            .unwrap(),
    );
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let mut service = tower_layer::Layer::layer(
        &IdempotencyLayer::new(f.idempotency.clone()),
        service_fn(move |event: LambdaEvent<Value>| {
            let counter = Arc::clone(&counter);
            async move {
                let n = counter.fetch_add(1, Ordering::Relaxed);
                if event.payload["fail"] == true {
                    return Err::<Value, Error>("boom".into());
                }
                Ok(json!({"order": event.payload["order_id"], "run": n}))
            }
        }),
    );
    let mut ctx = Context::default();
    ctx.deadline = START_MS + 5_000;
    let event = |payload: Value| LambdaEvent::new(payload, ctx.clone());

    let first = call(&mut service, event(json!({"order_id": "o-9"})))
        .await
        .unwrap();
    let again = call(&mut service, event(json!({"order_id": "o-9"})))
        .await
        .unwrap();
    assert_eq!(first, json!({"order": "o-9", "run": 0}));
    assert_eq!(again, first);

    let failed = call(
        &mut service,
        event(json!({"order_id": "o-10", "fail": true})),
    )
    .await;
    assert_eq!(failed.map_err(|e| e.to_string()), Err("boom".to_string()));
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    assert_eq!(f.store.records().len(), 1);
}
