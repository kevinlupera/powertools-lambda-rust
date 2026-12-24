use std::time::Duration;

use crate::error::IdempotencyError;
use powertools_common::KeyPath;

/// How keys are built and how long records last, like Powertools' `IdempotencyConfig`.
///
/// ```
/// use powertools_idempotency::IdempotencyConfig;
/// use std::time::Duration;
///
/// let config = IdempotencyConfig::new()
///     .with_event_key_jmespath("powertools_json(body).order_id")?
///     .with_payload_validation_jmespath("powertools_json(body).amount")?
///     .with_expires_after(Duration::from_secs(24 * 3600));
/// # Ok::<(), powertools_idempotency::IdempotencyError>(())
/// ```
#[derive(Debug, Clone)]
pub struct IdempotencyConfig {
    pub(crate) event_key: Option<KeyPath>,
    pub(crate) payload_validation: Option<KeyPath>,
    pub(crate) raise_on_no_idempotency_key: bool,
    pub(crate) expires_after: Duration,
    pub(crate) key_prefix: Option<String>,
}

impl Default for IdempotencyConfig {
    fn default() -> Self {
        Self {
            event_key: None,
            payload_validation: None,
            raise_on_no_idempotency_key: false,
            expires_after: Duration::from_secs(3600),
            key_prefix: None,
        }
    }
}

impl IdempotencyConfig {
    /// Whole event as the key, records kept for one hour.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Picks the part of the event that identifies a request (Powertools'
    /// `event_key_jmespath`). See [`KeyPath`] for the supported syntax.
    ///
    /// # Errors
    ///
    /// When the expression is outside the supported subset.
    pub fn with_event_key_jmespath(mut self, expression: &str) -> Result<Self, IdempotencyError> {
        self.event_key = Some(KeyPath::parse(expression)?);
        Ok(self)
    }

    /// Picks fields that must not change between calls with the same key (Powertools'
    /// `payload_validation_jmespath`); a change returns [`IdempotencyError::Validation`].
    ///
    /// # Errors
    ///
    /// When the expression is outside the supported subset.
    pub fn with_payload_validation_jmespath(
        mut self,
        expression: &str,
    ) -> Result<Self, IdempotencyError> {
        self.payload_validation = Some(KeyPath::parse(expression)?);
        Ok(self)
    }

    /// Fails with [`IdempotencyError::KeyNotFound`] instead of running without idempotency
    /// when the key expression finds nothing.
    #[must_use]
    pub fn with_raise_on_no_idempotency_key(mut self, raise: bool) -> Self {
        self.raise_on_no_idempotency_key = raise;
        self
    }

    /// How long a completed record answers repeated calls. Default one hour.
    #[must_use]
    pub fn with_expires_after(mut self, expires_after: Duration) -> Self {
        self.expires_after = expires_after;
        self
    }

    /// Replaces the `<function>.<handler>` part of the key with `prefix`, so keys are
    /// `<prefix>#<md5>`. Use it to keep keys stable when renaming the function.
    #[must_use]
    pub fn with_key_prefix(mut self, prefix: impl Into<String>) -> Self {
        self.key_prefix = Some(prefix.into());
        self
    }
}
