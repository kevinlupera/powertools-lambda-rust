---
name: powertools-rust-parameters
description: Reads settings and secrets in an AWS Lambda function written in Rust from SSM Parameter Store, Secrets Manager, AppConfig or DynamoDB, cached between invocations, using the powertools-lambda crate. Use when the user asks for configuration, feature flags, secrets, parameter store, AppConfig, or to match the Powertools parameters utility from Python or TypeScript.
---

# Cached parameters and secrets in a Rust Lambda

## 1. Pick sources and features

| Need | Feature | Store |
| --- | --- | --- |
| Plain settings, paths of settings | `parameters-ssm` | `SsmStore` |
| Credentials, API keys | `parameters-secrets` | `SecretsStore` |
| Feature flags, config with safe rollout | `parameters-appconfig` | `AppConfigStore` |
| Many values in one table | `parameters-dynamodb` | `DynamoDbStore` |

```toml
powertools-lambda = { version = "0.1", features = ["logger", "parameters-ssm", "parameters-secrets"] }
```

Permissions: `ssm:GetParameter` and `ssm:GetParametersByPath` (plus `kms:Decrypt` for
`SecureString`), `secretsmanager:GetSecretValue`, `appconfig:StartConfigurationSession` and
`appconfig:GetLatestConfiguration`, `dynamodb:GetItem` and `dynamodb:Query`.

## 2. Create providers once

Build each `Provider` in `main`, before `lambda_runtime::run`, and clone it into the handler.
A provider created inside the handler has an empty cache on every invocation.

```rust
let ssm = Provider::new(SsmStore::from_env().await);
let secrets = Provider::new(SecretsStore::from_env().await);
let service = ServiceBuilder::new()
    .layer(PowertoolsLayer::new())
    .service_fn(move |event| handler(ssm.clone(), secrets.clone(), event));
```

## 3. Read

```rust
let table = ssm.get("/orders/table").await?;
let db: DbConfig = secrets.get_json("orders/db").await?;
let fresh = ssm.get_with("/orders/rate", &GetOptions::new().force_fetch(true)).await?;
```

- Default cache: 5 seconds (`POWERTOOLS_PARAMETERS_MAX_AGE`). Use a longer `max_age` for values
  that rarely change, and `force_fetch` right after a failure caused by a rotated secret.
- `get_multiple("/orders/")` returns names relative to the path; add
  `GetOptions::new().recursive(true)` for sub-paths.
- AppConfig: `AppConfigStore::from_env("prod")`; the application is `POWERTOOLS_SERVICE_NAME`
  and `get("profile")` returns the profile's content.

## 4. Test

Swap the store for `MemoryStore::new().with("/orders/table", "test")`, or run the AWS stores
against an emulator by setting `AWS_ENDPOINT_URL`.
