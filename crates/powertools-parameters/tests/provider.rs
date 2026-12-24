//! Caching and transforms against the in-memory store.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use powertools_parameters::{GetOptions, MemoryStore, ParametersError, Provider};
use serde::Deserialize;

/// A provider whose clock only moves when the test moves it.
fn provider(store: &MemoryStore) -> (Provider<MemoryStore>, Arc<AtomicU64>) {
    let seconds = Arc::new(AtomicU64::new(0));
    let clock = Arc::clone(&seconds);
    let provider = Provider::from_lookup(store.clone(), |_| None)
        .with_clock(move || Duration::from_secs(clock.load(Ordering::Relaxed)));
    (provider, seconds)
}

#[tokio::test]
async fn values_are_cached_for_five_seconds_by_default() {
    let store = MemoryStore::new().with("/app/table", "orders-v1");
    let (params, clock) = provider(&store);
    assert_eq!(params.get("/app/table").await.unwrap(), "orders-v1");
    store.set("/app/table", "orders-v2");
    assert_eq!(params.get("/app/table").await.unwrap(), "orders-v1");
    assert_eq!(store.reads(), 1);

    clock.store(5, Ordering::Relaxed);
    assert_eq!(params.get("/app/table").await.unwrap(), "orders-v2");
    assert_eq!(store.reads(), 2);
}

#[tokio::test]
async fn per_call_options_change_caching() {
    let store = MemoryStore::new().with("/flag", "on");
    let (params, clock) = provider(&store);
    let long = GetOptions::new().max_age(Duration::from_secs(60));
    params.get_with("/flag", &long).await.unwrap();
    clock.store(30, Ordering::Relaxed);
    params.get_with("/flag", &long).await.unwrap();
    assert_eq!(store.reads(), 1);

    params
        .get_with("/flag", &GetOptions::new().force_fetch(true))
        .await
        .unwrap();
    assert_eq!(store.reads(), 2);

    let uncached = GetOptions::new().max_age(Duration::ZERO);
    params.clear_cache();
    params.get_with("/flag", &uncached).await.unwrap();
    params.get_with("/flag", &uncached).await.unwrap();
    assert_eq!(store.reads(), 4);
}

#[tokio::test]
async fn max_age_comes_from_the_environment() {
    let store = MemoryStore::new().with("/x", "1");
    let params = Provider::from_lookup(store.clone(), |key| {
        (key == "POWERTOOLS_PARAMETERS_MAX_AGE").then(|| "0".to_string())
    });
    params.get("/x").await.unwrap();
    params.get("/x").await.unwrap();
    assert_eq!(store.reads(), 2);
}

#[derive(Debug, Deserialize, PartialEq)]
struct Limits {
    max_items: u32,
}

#[tokio::test]
async fn json_values_are_parsed_or_rejected() {
    let store = MemoryStore::new()
        .with("/limits", r#"{"max_items": 25}"#)
        .with("/broken", "not json");
    let (params, _) = provider(&store);
    let limits: Limits = params.get_json("/limits").await.unwrap();
    assert_eq!(limits, Limits { max_items: 25 });
    let broken = params.get_json::<Limits>("/broken").await;
    assert!(
        matches!(broken, Err(ParametersError::Transform { ref name, .. }) if name == "/broken")
    );
    let missing = params.get("/nope").await;
    assert!(matches!(missing, Err(ParametersError::NotFound { ref name }) if name == "/nope"));
}

#[tokio::test]
async fn multiple_values_by_path() {
    let store = MemoryStore::new()
        .with("/app/db/host", "db.local")
        .with("/app/db/port", "5432")
        .with("/app/db/replica/host", "replica.local")
        .with("/other/x", "y");
    let (params, _) = provider(&store);
    let flat = params.get_multiple("/app/db").await.unwrap();
    assert_eq!(flat.len(), 2);
    assert_eq!(flat["host"], "db.local");
    let all = params
        .get_multiple_with("/app/db/", &GetOptions::new().recursive(true))
        .await
        .unwrap();
    assert_eq!(all.len(), 3);
    assert_eq!(all["replica/host"], "replica.local");
    params.get_multiple("/app/db").await.unwrap();
    assert_eq!(store.reads(), 2);
}
