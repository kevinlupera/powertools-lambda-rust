//! Every rule action and the flags API, with the examples from the Powertools docs.

use jiff::Timestamp;
use powertools_feature_flags::{FeatureFlags, FeatureFlagsError, Features};
use powertools_parameters::{MemoryStore, Provider};
use serde_json::{Value, json};

/// 2026-12-26 18:30 UTC, a Saturday.
fn saturday_evening() -> Timestamp {
    "2026-12-26T18:30:00Z"
        .parse()
        .unwrap_or(Timestamp::UNIX_EPOCH)
}

fn flags(document: &Value) -> FeatureFlags<MemoryStore> {
    let store = MemoryStore::new().with("features", document.to_string());
    FeatureFlags::new(Provider::from_lookup(store, |_| None), "features")
        .with_clock(saturday_evening)
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "owned values keep the test calls short"
)]
fn condition(action: &str, key: &str, value: Value) -> Value {
    json!({"default": false, "rules": {"rule": {"when_match": true, "conditions": [
        {"action": action, "key": key, "value": value}
    ]}}})
}

async fn on(action: &str, key: &str, value: Value, context: Value) -> bool {
    flags(&json!({"f": condition(action, key, value)}))
        .evaluate_bool("f", &context, false)
        .await
}

#[tokio::test]
async fn comparison_actions() {
    let ctx = json!({"tier": "premium", "age": 30, "email": "ana@example.com", "score": 7.5});
    assert!(on("EQUALS", "tier", json!("premium"), ctx.clone()).await);
    assert!(!on("EQUALS", "tier", json!("basic"), ctx.clone()).await);
    assert!(on("NOT_EQUALS", "tier", json!("basic"), ctx.clone()).await);
    assert!(on("EQUALS", "age", json!(30.0), ctx.clone()).await);
    assert!(on("KEY_GREATER_THAN_VALUE", "age", json!(18), ctx.clone()).await);
    assert!(
        on(
            "KEY_GREATER_THAN_OR_EQUAL_VALUE",
            "age",
            json!(30),
            ctx.clone()
        )
        .await
    );
    assert!(on("KEY_LESS_THAN_VALUE", "score", json!(8), ctx.clone()).await);
    assert!(
        on(
            "KEY_LESS_THAN_OR_EQUAL_VALUE",
            "score",
            json!(7.5),
            ctx.clone()
        )
        .await
    );
    assert!(!on("KEY_LESS_THAN_VALUE", "age", json!(18), ctx.clone()).await);
    assert!(on("STARTSWITH", "email", json!("ana@"), ctx.clone()).await);
    assert!(on("ENDSWITH", "email", json!("@example.com"), ctx.clone()).await);
    // Values that cannot be compared never match.
    assert!(!on("KEY_GREATER_THAN_VALUE", "tier", json!(3), ctx.clone()).await);
    // A missing key never matches, even NOT_EQUALS.
    assert!(!on("NOT_EQUALS", "plan", json!("x"), ctx).await);
}

#[tokio::test]
async fn membership_actions() {
    let ctx = json!({"country": "EC", "roles": ["admin", "dev"], "tags": "beta,canary"});
    assert!(on("KEY_IN_VALUE", "country", json!(["EC", "CO"]), ctx.clone()).await);
    assert!(on("IN", "country", json!(["EC"]), ctx.clone()).await);
    assert!(on("KEY_NOT_IN_VALUE", "country", json!(["US"]), ctx.clone()).await);
    assert!(on("NOT_IN", "country", json!(["US"]), ctx.clone()).await);
    assert!(on("VALUE_IN_KEY", "roles", json!("admin"), ctx.clone()).await);
    assert!(on("VALUE_IN_KEY", "tags", json!("canary"), ctx.clone()).await);
    assert!(on("VALUE_NOT_IN_KEY", "roles", json!("owner"), ctx.clone()).await);
    assert!(on("ANY_IN_VALUE", "roles", json!(["dev", "qa"]), ctx.clone()).await);
    assert!(!on("ALL_IN_VALUE", "roles", json!(["dev", "qa"]), ctx.clone()).await);
    assert!(
        on(
            "ALL_IN_VALUE",
            "roles",
            json!(["dev", "admin", "qa"]),
            ctx.clone()
        )
        .await
    );
    assert!(on("NONE_IN_VALUE", "roles", json!(["qa", "ops"]), ctx.clone()).await);
    assert!(!on("NONE_IN_VALUE", "roles", json!(["dev"]), ctx).await);
}

#[tokio::test]
async fn schedule_actions_use_the_time_zone() {
    let ctx = json!({});
    // 18:30 UTC is 19:30 in Copenhagen and 13:30 in Guayaquil.
    let copenhagen = json!({"START": "19:00", "END": "20:00", "TIMEZONE": "Europe/Copenhagen"});
    assert!(
        on(
            "SCHEDULE_BETWEEN_TIME_RANGE",
            "CURRENT_TIME",
            copenhagen,
            ctx.clone()
        )
        .await
    );
    let guayaquil = json!({"START": "19:00", "END": "20:00", "TIMEZONE": "America/Guayaquil"});
    assert!(
        !on(
            "SCHEDULE_BETWEEN_TIME_RANGE",
            "CURRENT_TIME",
            guayaquil,
            ctx.clone()
        )
        .await
    );
    let overnight = json!({"START": "18:00", "END": "02:00"});
    assert!(
        on(
            "SCHEDULE_BETWEEN_TIME_RANGE",
            "CURRENT_TIME",
            overnight,
            ctx.clone()
        )
        .await
    );

    let holidays = json!({"START": "2026-12-25T12:00:00", "END": "2026-12-31T23:59:59", "TIMEZONE": "America/New_York"});
    assert!(
        on(
            "SCHEDULE_BETWEEN_DATETIME_RANGE",
            "CURRENT_DATETIME",
            holidays,
            ctx.clone()
        )
        .await
    );
    let later = json!({"START": "2027-01-01T00:00:00", "END": "2027-01-02T00:00:00"});
    assert!(
        !on(
            "SCHEDULE_BETWEEN_DATETIME_RANGE",
            "CURRENT_DATETIME",
            later,
            ctx.clone()
        )
        .await
    );

    let weekend = json!({"DAYS": ["SATURDAY", "SUNDAY"], "TIMEZONE": "America/New_York"});
    assert!(
        on(
            "SCHEDULE_BETWEEN_DAYS_OF_WEEK",
            "CURRENT_DAY_OF_WEEK",
            weekend,
            ctx.clone()
        )
        .await
    );
    // In Auckland it is already Sunday 07:30.
    let saturday_only = json!({"DAYS": ["SATURDAY"], "TIMEZONE": "Pacific/Auckland"});
    assert!(
        !on(
            "SCHEDULE_BETWEEN_DAYS_OF_WEEK",
            "CURRENT_DAY_OF_WEEK",
            saturday_only,
            ctx
        )
        .await
    );
}

#[tokio::test]
async fn modulo_range_rolls_out_to_a_share_of_users() {
    let twenty_percent = json!({"BASE": 100, "START": 0, "END": 19});
    let mut enabled = 0;
    for user_id in 0..1000 {
        if on(
            "MODULO_RANGE",
            "user_id",
            twenty_percent.clone(),
            json!({"user_id": user_id}),
        )
        .await
        {
            enabled += 1;
        }
    }
    assert_eq!(enabled, 200);
    assert!(
        on(
            "MODULO_RANGE",
            "user_id",
            twenty_percent,
            json!({"user_id": "1205"})
        )
        .await
    );
}

#[tokio::test]
async fn rules_in_order_static_flags_and_non_boolean_values() {
    let document = json!({
        "ten_percent_off_campaign": {"default": true},
        "premium_features": {
            "boolean_type": false,
            "default": [],
            "rules": {
                "customer tier equals premium": {
                    "when_match": ["no_ads", "no_limits", "chat"],
                    "conditions": [{"action": "EQUALS", "key": "tier", "value": "premium"}]
                }
            }
        },
        "discount": {
            "boolean_type": false,
            "default": 0,
            "rules": {
                "gold": {"when_match": 15, "conditions": [{"action": "EQUALS", "key": "tier", "value": "gold"}]},
                "any paid tier": {"when_match": 5, "conditions": [{"action": "KEY_IN_VALUE", "key": "tier", "value": ["gold", "silver"]}]}
            }
        }
    });
    let flags = flags(&document);
    assert!(
        flags
            .evaluate_bool("ten_percent_off_campaign", &json!({}), false)
            .await
    );
    let premium: Vec<String> = flags
        .evaluate_as("premium_features", &json!({"tier": "premium"}), Vec::new())
        .await;
    assert_eq!(premium, ["no_ads", "no_limits", "chat"]);
    assert_eq!(
        flags
            .evaluate("discount", &json!({"tier": "gold"}), json!(0))
            .await,
        15
    );
    assert_eq!(
        flags
            .evaluate("discount", &json!({"tier": "silver"}), json!(0))
            .await,
        5
    );
    assert_eq!(
        flags
            .evaluate("discount", &json!({"tier": "free"}), json!(0))
            .await,
        0
    );
    assert_eq!(
        flags
            .evaluate("missing", &json!({}), json!("fallback"))
            .await,
        "fallback"
    );

    let enabled = flags.enabled_features(&json!({"tier": "premium"})).await;
    assert_eq!(enabled, ["ten_percent_off_campaign"]);
}

#[tokio::test]
async fn envelopes_and_failures_fall_back_to_the_default() {
    let document = json!({"logging": {"level": "INFO"}, "features": {"beta": {"default": true}}});
    let enveloped = flags(&document).with_envelope("features").unwrap();
    assert!(enveloped.evaluate_bool("beta", &json!({}), false).await);
    assert_eq!(
        enveloped.raw_configuration().await.unwrap()["logging"]["level"],
        "INFO"
    );

    let empty = FeatureFlags::new(
        Provider::from_lookup(MemoryStore::new(), |_| None),
        "features",
    );
    assert!(empty.evaluate_bool("beta", &json!({}), true).await);
    assert!(matches!(
        empty.configuration().await,
        Err(FeatureFlagsError::Store(_))
    ));
    assert_eq!(empty.enabled_features(&json!({})).await.len(), 0);

    let broken = flags(&json!({"beta": {"default": "yes"}}));
    assert!(!broken.evaluate_bool("beta", &json!({}), false).await);
}

#[test]
fn schema_errors_name_the_feature_and_the_problem() {
    let cases = [
        json!({"a": {"rules": {}}}),
        json!({"a": {"default": "x"}}),
        json!({"a": {"default": false, "rules": {"r": {"when_match": true, "conditions": []}}}}),
        json!({"a": {"default": false, "rules": {"r": {"when_match": true, "conditions": [{"action": "LIKE", "key": "k", "value": 1}]}}}}),
        json!({"a": {"default": false, "rules": {"r": {"when_match": true, "conditions": [{"action": "MODULO_RANGE", "key": "k", "value": {"BASE": 0, "START": 0, "END": 1}}]}}}}),
        json!({"a": {"default": false, "rules": {"r": {"when_match": true, "conditions": [{"action": "SCHEDULE_BETWEEN_TIME_RANGE", "key": "CURRENT_TIME", "value": {"START": "1:00", "END": "2:00", "TIMEZONE": "Mars/Olympus"}}]}}}}),
        json!({"a": {"default": 1, "boolean_type": false, "rules": {"r": {"when_match": 2}}}}),
        json!([1, 2]),
    ];
    let messages: Vec<String> = cases
        .iter()
        .map(|case| Features::parse(case).map_or_else(|e| e.to_string(), |_| "ok".into()))
        .collect();
    insta::assert_json_snapshot!(messages);
}
