---
name: powertools-rust-feature-flags
description: Adds feature flags to an AWS Lambda function written in Rust with the powertools-lambda crate, read from AppConfig with the Powertools schema, including percentage rollouts, per-customer rules, time windows and non-boolean values. Use when the user asks for feature flags, toggles, canary or percentage rollouts, A/B tests, kill switches, AppConfig flags, or to match the Powertools feature flags from Python or TypeScript.
---

# Feature flags in a Rust Lambda

## 1. Store the document in AppConfig

Create an application (the service name), an environment and a freeform configuration
profile, usually `features`, holding a JSON document in the Powertools schema. Deploy it with
a strategy that fits the risk; flags are cached in the function for 5 seconds by default
(`POWERTOOLS_PARAMETERS_MAX_AGE`). The role needs `appconfig:StartConfigurationSession` and
`appconfig:GetLatestConfiguration`.

## 2. Dependencies

```toml
powertools-lambda = { version = "0.1", features = ["logger", "parameters", "feature-flags-appconfig"] }
```

## 3. Write the rules

Pick the action that says what you mean:

| Goal | Action and value |
| --- | --- |
| Kill switch or launch | no rules, `"default": true` |
| One customer tier | `EQUALS` on `tier` |
| A list of countries or ids | `KEY_IN_VALUE` with a list |
| Internal users | `ENDSWITH` on `email`, such as `"@mycompany.com"` |
| Percentage rollout | `MODULO_RANGE` on a numeric id, `{"BASE": 100, "START": 0, "END": 9}` for 10% |
| Business hours | `SCHEDULE_BETWEEN_TIME_RANGE` on `CURRENT_TIME` with `TIMEZONE` |
| Campaign dates | `SCHEDULE_BETWEEN_DATETIME_RANGE` on `CURRENT_DATETIME`, times without offset plus `TIMEZONE` |
| Weekends | `SCHEDULE_BETWEEN_DAYS_OF_WEEK` on `CURRENT_DAY_OF_WEEK`, `{"DAYS": ["SATURDAY", "SUNDAY"]}` |

All conditions of a rule must match; rules run in order and the first match wins. Use
`"boolean_type": false` for values such as a discount number or a list of perks.

## 4. Evaluate

```rust
let flags = FeatureFlags::new(Provider::new(AppConfigStore::from_env("prod").await), "features");
let ctx = json!({"user_id": user.id, "tier": user.tier, "email": user.email});
if flags.evaluate_bool("new_checkout", &ctx, false).await { /* ... */ }
let discount: u32 = flags.evaluate_as("shipping_discount", &ctx, 0).await;
```

- Create `FeatureFlags` once in `main` and clone it into the handler.
- Always pass a safe default: it is returned when AppConfig fails or the document is invalid.
- Put only what the rules need in the context; never secrets.

## 5. Test

Load the same JSON file into `MemoryStore` and use `with_clock` to pin the time for schedule
rules; or call `Features::parse` and `evaluate_feature` directly.
