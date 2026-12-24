//! Example Lambda function whose checkout behavior comes from feature flags: a percentage
//! rollout, premium features, a weekend discount and a holiday banner.
//!
//! With `APPCONFIG_ENVIRONMENT` set, flags come from AppConfig (application
//! `POWERTOOLS_SERVICE_NAME`, configuration profile `features`). Without it, they come from the
//! bundled `features.json`, so `scripts/run-example.sh checkout-flags` works offline.

use lambda_runtime::{Error, LambdaEvent, tower::ServiceBuilder};
use powertools_lambda::PowertoolsLayer;
use powertools_lambda::feature_flags::{AppConfigStore, FeatureFlags};
use powertools_lambda::logger::Logger;
use powertools_lambda::parameters::{MemoryStore, ParameterStore, Provider};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Deserialize)]
struct Customer {
    user_id: u64,
    email: String,
    tier: String,
    country: String,
}

#[derive(Debug, Serialize)]
struct Experience {
    user_id: u64,
    new_checkout: bool,
    premium_features: Vec<String>,
    shipping_discount: u32,
    holiday_banner: bool,
    enabled: Vec<String>,
}

async fn handle<S: ParameterStore>(
    flags: FeatureFlags<S>,
    event: LambdaEvent<Customer>,
) -> Result<Experience, Error> {
    let customer = event.payload;
    let context = json!({
        "user_id": customer.user_id,
        "email": customer.email,
        "tier": customer.tier,
        "country": customer.country,
    });
    let experience = Experience {
        user_id: customer.user_id,
        new_checkout: flags.evaluate_bool("new_checkout", &context, false).await,
        premium_features: flags
            .evaluate_as("premium_features", &context, Vec::new())
            .await,
        shipping_discount: flags.evaluate_as("shipping_discount", &context, 0).await,
        holiday_banner: flags.evaluate_bool("holiday_banner", &context, false).await,
        enabled: flags.enabled_features(&context).await,
    };
    tracing::info!(
        user_id = experience.user_id,
        new_checkout = experience.new_checkout,
        "flags evaluated"
    );
    Ok(experience)
}

async fn serve<S: ParameterStore + Clone>(flags: FeatureFlags<S>) -> Result<(), Error> {
    let service = ServiceBuilder::new()
        .layer(PowertoolsLayer::new())
        .service_fn(move |event| handle(flags.clone(), event));
    lambda_runtime::run(service).await
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    Logger::from_env().init()?;
    if let Ok(environment) = std::env::var("APPCONFIG_ENVIRONMENT") {
        let store = AppConfigStore::from_env(environment).await;
        Box::pin(serve(FeatureFlags::new(Provider::new(store), "features"))).await
    } else {
        tracing::warn!("APPCONFIG_ENVIRONMENT not set: using the bundled features.json");
        let store = MemoryStore::new().with("features", include_str!("../features.json"));
        // Boxed so the two different service types do not make one huge future.
        Box::pin(serve(FeatureFlags::new(Provider::new(store), "features"))).await
    }
}
