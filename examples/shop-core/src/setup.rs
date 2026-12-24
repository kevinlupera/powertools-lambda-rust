//! Everything the shop functions create once per execution environment.
//!
//! In AWS, `SHOP_PARAMETERS_PATH` (such as `/shop`) names an SSM path that holds
//! `orders-table`, `orders-queue-url`, `idempotency-table` and `payment-secret` (the name of a
//! Secrets Manager secret), and `APPCONFIG_ENVIRONMENT` turns on flags from AppConfig. Without
//! them, orders, idempotency records and flags live in memory.

use lambda_runtime::Error;
use powertools_lambda::feature_flags::{AppConfigStore, FeatureFlags};
use powertools_lambda::idempotency::{
    self, DataRecord, DynamoDbStore, PersistenceStore, PutOutcome, StoreError,
};
use powertools_lambda::parameters::{
    self, FetchOptions, ParameterStore, ParametersError, Provider, SecretsStore, SsmStore,
};

use crate::{BUNDLED_FEATURES, Backend};

/// Idempotency records in DynamoDB, or in memory for local runs. Shows that any type can be a
/// [`PersistenceStore`].
#[derive(Clone, Debug)]
pub enum RecordStore {
    /// A DynamoDB table with partition key `id`.
    DynamoDb(Box<DynamoDbStore>),
    /// Process memory.
    Memory(idempotency::MemoryStore),
}

impl PersistenceStore for RecordStore {
    async fn put_in_progress(
        &self,
        record: &DataRecord,
        now_ms: u64,
    ) -> Result<PutOutcome, StoreError> {
        match self {
            Self::DynamoDb(store) => store.put_in_progress(record, now_ms).await,
            Self::Memory(store) => store.put_in_progress(record, now_ms).await,
        }
    }

    async fn get(&self, key: &str) -> Result<Option<DataRecord>, StoreError> {
        match self {
            Self::DynamoDb(store) => store.get(key).await,
            Self::Memory(store) => store.get(key).await,
        }
    }

    async fn update(&self, record: &DataRecord) -> Result<(), StoreError> {
        match self {
            Self::DynamoDb(store) => store.update(record).await,
            Self::Memory(store) => store.update(record).await,
        }
    }

    async fn delete(&self, key: &str) -> Result<(), StoreError> {
        match self {
            Self::DynamoDb(store) => store.delete(key).await,
            Self::Memory(store) => store.delete(key).await,
        }
    }
}

/// Where feature flags and secrets come from: AWS, or bundled values for local runs. Shows
/// that any type can be a [`ParameterStore`].
#[derive(Clone, Debug)]
pub enum ConfigStore {
    /// AppConfig, for the flags document.
    AppConfig(AppConfigStore),
    /// Secrets Manager, for the payment key.
    Secrets(SecretsStore),
    /// Bundled values.
    Memory(parameters::MemoryStore),
}

impl ParameterStore for ConfigStore {
    async fn fetch(&self, name: &str, options: FetchOptions) -> Result<String, ParametersError> {
        match self {
            Self::AppConfig(store) => store.fetch(name, options).await,
            Self::Secrets(store) => store.fetch(name, options).await,
            Self::Memory(store) => store.fetch(name, options).await,
        }
    }
}

/// What both functions share.
#[derive(Clone, Debug)]
pub struct Shop {
    /// Orders table and queue.
    pub backend: Backend,
    /// Idempotency records.
    pub records: RecordStore,
    /// Feature flags from the `features` profile.
    pub flags: FeatureFlags<ConfigStore>,
    /// The payment gateway key, cached.
    pub secrets: Provider<ConfigStore>,
    /// Name of the payment key secret.
    pub payment_secret: String,
}

impl Shop {
    /// Reads the settings from SSM and connects to AWS; or, without `SHOP_PARAMETERS_PATH`,
    /// builds the local, in-memory shop.
    ///
    /// # Errors
    ///
    /// When SSM cannot be read or a setting is missing.
    pub async fn from_env() -> Result<Self, Error> {
        let Ok(path) = std::env::var("SHOP_PARAMETERS_PATH") else {
            tracing::warn!("SHOP_PARAMETERS_PATH not set: the shop runs in memory");
            return Ok(Self::local());
        };
        // One SSM call for every setting, cached for the life of the execution environment.
        let ssm = Provider::new(SsmStore::from_env().await);
        let settings = ssm.get_multiple(&path).await?;
        let setting = |name: &str| -> Result<String, Error> {
            settings
                .get(name)
                .cloned()
                .ok_or_else(|| format!("{path}/{name} is not set").into())
        };
        let flags_store = match std::env::var("APPCONFIG_ENVIRONMENT") {
            Ok(environment) => ConfigStore::AppConfig(AppConfigStore::from_env(environment).await),
            Err(_) => bundled_flags(),
        };
        Ok(Self {
            backend: Backend::aws(setting("orders-table")?, setting("orders-queue-url")?).await,
            records: RecordStore::DynamoDb(Box::new(
                DynamoDbStore::from_env(setting("idempotency-table")?).await,
            )),
            flags: FeatureFlags::new(Provider::new(flags_store), "features"),
            secrets: Provider::new(ConfigStore::Secrets(SecretsStore::from_env().await)),
            payment_secret: setting("payment-secret")?,
        })
    }

    /// The in-memory shop used by `scripts/run-example.sh`.
    #[must_use]
    pub fn local() -> Self {
        let secrets = parameters::MemoryStore::new().with("payment-key", "local-test-key");
        Self {
            backend: Backend::memory(),
            records: RecordStore::Memory(idempotency::MemoryStore::new()),
            flags: FeatureFlags::new(Provider::new(bundled_flags()), "features"),
            secrets: Provider::new(ConfigStore::Memory(secrets)),
            payment_secret: "payment-key".into(),
        }
    }
}

fn bundled_flags() -> ConfigStore {
    ConfigStore::Memory(parameters::MemoryStore::new().with("features", BUNDLED_FEATURES))
}
