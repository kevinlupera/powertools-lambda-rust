use std::fmt;
use std::sync::Arc;

use jiff::Timestamp;
use powertools_common::KeyPath;
use powertools_parameters::{ParameterStore, Provider};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::error::FeatureFlagsError;
use crate::rules::evaluate_feature;
use crate::schema::Features;

type Clock = Arc<dyn Fn() -> Timestamp + Send + Sync>;

/// Feature flags read from a parameters [`Provider`] (AppConfig in AWS), cached for the
/// provider's `max_age`, and evaluated against a context, like Powertools' `FeatureFlags`.
///
/// ```
/// use powertools_feature_flags::FeatureFlags;
/// use powertools_parameters::{MemoryStore, Provider};
/// use serde_json::json;
///
/// # async fn run() {
/// let document = json!({
///     "premium_features": {
///         "default": false,
///         "rules": {
///             "customer tier equals premium": {
///                 "when_match": true,
///                 "conditions": [{"action": "EQUALS", "key": "tier", "value": "premium"}]
///             }
///         }
///     }
/// });
/// let store = MemoryStore::new().with("features", document.to_string());
/// let flags = FeatureFlags::new(Provider::new(store), "features");
/// assert!(flags.evaluate_bool("premium_features", &json!({"tier": "premium"}), false).await);
/// # }
/// ```
pub struct FeatureFlags<S> {
    provider: Provider<S>,
    name: String,
    envelope: Option<KeyPath>,
    clock: Clock,
}

impl<S> Clone for FeatureFlags<S> {
    fn clone(&self) -> Self {
        Self {
            provider: self.provider.clone(),
            name: self.name.clone(),
            envelope: self.envelope.clone(),
            clock: Arc::clone(&self.clock),
        }
    }
}

impl<S> fmt::Debug for FeatureFlags<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FeatureFlags")
            .field("name", &self.name)
            .field("envelope", &self.envelope)
            .finish_non_exhaustive()
    }
}

impl<S: ParameterStore> FeatureFlags<S> {
    /// Reads the document called `name` (the AppConfig configuration profile) from `provider`.
    #[must_use]
    pub fn new(provider: Provider<S>, name: impl Into<String>) -> Self {
        Self {
            provider,
            name: name.into(),
            envelope: None,
            clock: Arc::new(Timestamp::now),
        }
    }

    /// Reads the flags from part of a larger document, such as `features`.
    ///
    /// # Errors
    ///
    /// [`FeatureFlagsError::InvalidEnvelope`] for an unsupported expression.
    pub fn with_envelope(mut self, envelope: &str) -> Result<Self, FeatureFlagsError> {
        self.envelope = Some(KeyPath::parse(envelope)?);
        Ok(self)
    }

    /// Takes the current time from `clock`, for the schedule actions in tests.
    #[must_use]
    pub fn with_clock(mut self, clock: impl Fn() -> Timestamp + Send + Sync + 'static) -> Self {
        self.clock = Arc::new(clock);
        self
    }

    /// The whole stored document, before the envelope, like `get_raw_configuration`.
    ///
    /// # Errors
    ///
    /// [`FeatureFlagsError::Store`] when the store fails or the document is not JSON.
    pub async fn raw_configuration(&self) -> Result<Value, FeatureFlagsError> {
        Ok(self.provider.get_json(&self.name).await?)
    }

    /// The checked feature flags.
    ///
    /// # Errors
    ///
    /// [`FeatureFlagsError::Store`] or [`FeatureFlagsError::Schema`].
    pub async fn configuration(&self) -> Result<Features, FeatureFlagsError> {
        let raw = self.raw_configuration().await?;
        let document = match &self.envelope {
            Some(envelope) => envelope.search(&raw),
            None => raw,
        };
        Features::parse(&document)
    }

    /// The value of feature `name` for `context`: the first matching rule's `when_match`, or
    /// the feature's default. When the feature does not exist, or the store or schema fails,
    /// returns `default` and logs a warning, like Powertools.
    pub async fn evaluate(&self, name: &str, context: &Value, default: Value) -> Value {
        match self.configuration().await {
            Ok(features) => {
                if let Some(feature) = features.get(name) {
                    evaluate_feature(feature, context, (self.clock)())
                } else {
                    tracing::debug!(feature = name, "feature flag not found, using the default");
                    default
                }
            }
            Err(error) => {
                tracing::warn!(feature = name, %error, "feature flags unavailable, using the default");
                default
            }
        }
    }

    /// [`evaluate`](Self::evaluate) for a boolean flag.
    pub async fn evaluate_bool(&self, name: &str, context: &Value, default: bool) -> bool {
        self.evaluate(name, context, Value::Bool(default))
            .await
            .as_bool()
            .unwrap_or(default)
    }

    /// [`evaluate`](Self::evaluate) for a non-boolean flag, read as `T`; `default` when the
    /// value does not fit `T`.
    pub async fn evaluate_as<T: DeserializeOwned>(
        &self,
        name: &str,
        context: &Value,
        default: T,
    ) -> T {
        let value = self.evaluate(name, context, Value::Null).await;
        if value.is_null() {
            return default;
        }
        serde_json::from_value(value).unwrap_or(default)
    }

    /// The names of the boolean features that are on for `context`, with one store read,
    /// like `get_enabled_features`. Empty when the store or schema fails.
    pub async fn enabled_features(&self, context: &Value) -> Vec<String> {
        let features = match self.configuration().await {
            Ok(features) => features,
            Err(error) => {
                tracing::warn!(%error, "feature flags unavailable, no feature is enabled");
                return Vec::new();
            }
        };
        let now = (self.clock)();
        features
            .iter()
            .filter(|(_, feature)| feature.boolean_type)
            .filter(|(_, feature)| evaluate_feature(feature, context, now) == Value::Bool(true))
            .map(|(name, _)| name.to_string())
            .collect()
    }
}
