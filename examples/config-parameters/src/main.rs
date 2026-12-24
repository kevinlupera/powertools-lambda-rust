//! Example Lambda function that reads its settings with the Powertools parameters utility:
//! a table name from SSM, an API key from Secrets Manager and feature flags from AppConfig,
//! each cached between invocations.
//!
//! Environment: `TABLE_PARAMETER` (SSM name), `API_KEY_SECRET` (secret name),
//! `POWERTOOLS_SERVICE_NAME` (AppConfig application), `APPCONFIG_ENVIRONMENT` and
//! `APPCONFIG_PROFILE`. It needs AWS or an emulator, so it has no local `events.json`.

use std::collections::HashMap;

use lambda_runtime::{Error, LambdaEvent, tower::ServiceBuilder};
use powertools_lambda::PowertoolsLayer;
use powertools_lambda::logger::Logger;
use powertools_lambda::parameters::{AppConfigStore, Provider, SecretsStore, SsmStore};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
struct Request {
    feature: String,
}

#[derive(Debug, Serialize)]
struct Answer {
    table: String,
    api_key_length: usize,
    feature: String,
    enabled: bool,
}

#[derive(Clone)]
struct Settings {
    ssm: Provider<SsmStore>,
    secrets: Provider<SecretsStore>,
    flags: Provider<AppConfigStore>,
    table_parameter: String,
    api_key_secret: String,
    profile: String,
}

async fn handle(settings: Settings, event: LambdaEvent<Request>) -> Result<Answer, Error> {
    let table = settings.ssm.get(&settings.table_parameter).await?;
    let api_key = settings.secrets.get(&settings.api_key_secret).await?;
    let flags: HashMap<String, bool> = settings.flags.get_json(&settings.profile).await?;
    let feature = event.payload.feature;
    let enabled = flags.get(&feature).copied().unwrap_or(false);
    tracing::info!(%table, %feature, enabled, "settings read");
    Ok(Answer {
        table,
        api_key_length: api_key.len(),
        feature,
        enabled,
    })
}

fn env(name: &str) -> Result<String, Error> {
    std::env::var(name).map_err(|_| format!("{name} is not set").into())
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    Logger::from_env().init()?;
    // Created once per execution environment, so the cache lives across invocations.
    let settings = Settings {
        ssm: Provider::new(SsmStore::from_env().await),
        secrets: Provider::new(SecretsStore::from_env().await),
        flags: Provider::new(AppConfigStore::from_env(env("APPCONFIG_ENVIRONMENT")?).await),
        table_parameter: env("TABLE_PARAMETER")?,
        api_key_secret: env("API_KEY_SECRET")?,
        profile: env("APPCONFIG_PROFILE")?,
    };
    let service = ServiceBuilder::new()
        .layer(PowertoolsLayer::new())
        .service_fn(move |event| handle(settings.clone(), event));
    lambda_runtime::run(service).await
}
