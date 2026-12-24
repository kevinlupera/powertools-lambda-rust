use std::fmt;
use std::future::Future;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use md5::{Digest, Md5};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::config::IdempotencyConfig;
use crate::error::{IdempotencyError, RunError};
use crate::pyjson::python_json;
use crate::record::{DataRecord, Status};
use crate::store::{PersistenceStore, PutOutcome};

/// How many times a record that changed under us is read again, like Powertools.
const MAX_RETRIES: usize = 2;
/// Function name used when `AWS_LAMBDA_FUNCTION_NAME` is not set, like Powertools.
const DEFAULT_FUNCTION_NAME: &str = "test-func";
/// Default handler name in the key: `<function>.handler#<md5>`.
pub const DEFAULT_HANDLER_NAME: &str = "handler";

type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// md5 of `value` as Python's `json.dumps(value, sort_keys=True)`, in lowercase hex.
///
/// ```
/// use powertools_idempotency::hash_payload;
///
/// // Python: hashlib.md5(json.dumps({"user": "u1"}, sort_keys=True).encode()).hexdigest()
/// let hash = hash_payload(&serde_json::json!({"user": "u1"}));
/// assert_eq!(hash, "300329779ce3fcde858c330357850e43");
/// ```
#[must_use]
pub fn hash_payload(value: &Value) -> String {
    let digest = Md5::digest(python_json(value).as_bytes());
    digest
        .iter()
        .fold(String::with_capacity(32), |mut out, byte| {
            use std::fmt::Write as _;
            let _ = write!(out, "{byte:02x}");
            out
        })
}

/// Whether Powertools would call this extracted key missing (Python falsy, or a list of
/// nulls).
fn is_missing(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Bool(b) => !b,
        Value::Number(n) => n.as_f64() == Some(0.0),
        Value::String(s) => s.is_empty(),
        Value::Array(items) => items.iter().all(Value::is_null),
        Value::Object(map) => map.is_empty(),
    }
}

/// Makes a handler idempotent: a repeated request with the same key gets the stored response
/// instead of running the handler again, like Powertools for AWS Lambda.
///
/// 1. Builds the key from the event (or the part `event_key_jmespath` picks).
/// 2. Saves an `INPROGRESS` record with a conditional write; a concurrent duplicate gets
///    [`IdempotencyError::AlreadyInProgress`].
/// 3. Runs the handler. On success the record becomes `COMPLETED` with the response; on error
///    it is deleted so a retry runs again.
///
/// Use [`IdempotencyLayer`](crate::IdempotencyLayer) for a whole handler, or
/// [`run`](Self::run) for one piece of work, such as one SQS record.
pub struct Idempotency<S> {
    inner: Arc<Inner<S>>,
}

struct Inner<S> {
    store: S,
    config: IdempotencyConfig,
    function_name: String,
    handler_name: String,
    disabled: bool,
    clock: Clock,
}

impl<S> Clone for Idempotency<S> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<S> fmt::Debug for Idempotency<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Idempotency")
            .field("config", &self.inner.config)
            .field("function_name", &self.inner.function_name)
            .field("handler_name", &self.inner.handler_name)
            .field("disabled", &self.inner.disabled)
            .finish_non_exhaustive()
    }
}

impl<S: PersistenceStore> Idempotency<S> {
    /// Uses `store`, reading `AWS_LAMBDA_FUNCTION_NAME` and `POWERTOOLS_IDEMPOTENCY_DISABLED`
    /// from the environment.
    #[must_use]
    pub fn new(store: S) -> Self {
        Self::from_lookup(store, |key| std::env::var(key).ok())
    }

    /// Same as [`new`](Self::new), reading values through `lookup`.
    #[must_use]
    pub fn from_lookup(store: S, lookup: impl Fn(&str) -> Option<String>) -> Self {
        let disabled = lookup("POWERTOOLS_IDEMPOTENCY_DISABLED").is_some_and(|v| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "true" | "1" | "yes" | "on"
            )
        });
        Self {
            inner: Arc::new(Inner {
                store,
                config: IdempotencyConfig::default(),
                function_name: lookup("AWS_LAMBDA_FUNCTION_NAME")
                    .filter(|v| !v.trim().is_empty())
                    .unwrap_or_else(|| DEFAULT_FUNCTION_NAME.into()),
                handler_name: DEFAULT_HANDLER_NAME.into(),
                disabled,
                clock: Arc::new(now_millis),
            }),
        }
    }

    fn change(self, apply: impl FnOnce(&mut Inner<S>)) -> Self
    where
        S: Clone,
    {
        let mut inner = match Arc::try_unwrap(self.inner) {
            Ok(inner) => inner,
            Err(shared) => Inner {
                store: shared.store.clone(),
                config: shared.config.clone(),
                function_name: shared.function_name.clone(),
                handler_name: shared.handler_name.clone(),
                disabled: shared.disabled,
                clock: Arc::clone(&shared.clock),
            },
        };
        apply(&mut inner);
        Self {
            inner: Arc::new(inner),
        }
    }

    /// Sets the key expression, validation and expiry.
    #[must_use]
    pub fn with_config(self, config: IdempotencyConfig) -> Self
    where
        S: Clone,
    {
        self.change(|inner| inner.config = config)
    }

    /// Name of the handler in the key, `handler` by default: `<function>.<name>#<md5>`. Give
    /// each idempotent piece of work in one function its own name.
    #[must_use]
    pub fn with_handler_name(self, name: impl Into<String>) -> Self
    where
        S: Clone,
    {
        let name = name.into();
        self.change(|inner| inner.handler_name = name)
    }

    /// Reads the time, in milliseconds since the Unix epoch, from `clock`.
    #[must_use]
    pub fn with_clock(self, clock: impl Fn() -> u64 + Send + Sync + 'static) -> Self
    where
        S: Clone,
    {
        self.change(|inner| inner.clock = Arc::new(clock))
    }

    /// The store records are kept in.
    #[must_use]
    pub fn store(&self) -> &S {
        &self.inner.store
    }

    /// The idempotency key for `payload`, or `None` when the key expression finds nothing.
    ///
    /// # Errors
    ///
    /// [`IdempotencyError::KeyNotFound`] when nothing is found and
    /// `raise_on_no_idempotency_key` is on.
    pub fn key_for(&self, payload: &Value) -> Result<Option<String>, IdempotencyError> {
        let config = &self.inner.config;
        let data = match &config.event_key {
            Some(path) => path.search(payload),
            None => payload.clone(),
        };
        if is_missing(&data) {
            if config.raise_on_no_idempotency_key {
                return Err(IdempotencyError::KeyNotFound {
                    expression: config
                        .event_key
                        .as_ref()
                        .map_or_else(|| "(whole event)".into(), ToString::to_string),
                });
            }
            return Ok(None);
        }
        let prefix = config
            .key_prefix
            .clone()
            .unwrap_or_else(|| format!("{}.{}", self.inner.function_name, self.inner.handler_name));
        Ok(Some(format!("{prefix}#{}", hash_payload(&data))))
    }

    fn validation_hash(&self, payload: &Value) -> Option<String> {
        self.inner
            .config
            .payload_validation
            .as_ref()
            .map(|path| hash_payload(&path.search(payload)))
    }

    /// Runs `handler` once per idempotency key of `payload`. `deadline_ms` is the invocation's
    /// deadline (`lambda_runtime::Context::deadline`): past it, an `INPROGRESS` record is
    /// treated as abandoned and the next call runs again.
    ///
    /// # Errors
    ///
    /// [`RunError::Handler`] with the handler's error, or [`RunError::Idempotency`].
    pub async fn run<R, E, F, Fut>(
        &self,
        payload: &Value,
        deadline_ms: Option<u64>,
        handler: F,
    ) -> Result<R, RunError<E>>
    where
        R: Serialize + DeserializeOwned,
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<R, E>>,
    {
        if self.inner.disabled {
            return handler().await.map_err(RunError::Handler);
        }
        let Some(key) = self.key_for(payload)? else {
            tracing::warn!("no idempotency key found in the event; running without idempotency");
            return handler().await.map_err(RunError::Handler);
        };
        let validation = self.validation_hash(payload);
        let expires_after = self.inner.config.expires_after.as_secs();

        let mut attempt = 0;
        loop {
            let now_ms = (self.inner.clock)();
            let record = DataRecord {
                key: key.clone(),
                status: Status::InProgress,
                expiration: now_ms / 1000 + expires_after,
                in_progress_expiration: deadline_ms,
                data: None,
                validation: validation.clone(),
            };
            let outcome = self
                .inner
                .store
                .put_in_progress(&record, now_ms)
                .await
                .map_err(IdempotencyError::Persistence)?;
            let existing = match outcome {
                PutOutcome::Saved => break,
                PutOutcome::Exists(Some(existing)) => Some(existing),
                PutOutcome::Exists(None) => self
                    .inner
                    .store
                    .get(&key)
                    .await
                    .map_err(IdempotencyError::Persistence)?,
            };
            if let Some(existing) = existing {
                if validation.is_some() && existing.validation != validation {
                    return Err(IdempotencyError::Validation { key }.into());
                }
                if !existing.is_expired(now_ms) {
                    return match existing.status {
                        Status::Completed => {
                            let data = existing.data.as_deref().unwrap_or("null");
                            serde_json::from_str(data)
                                .map_err(|e| IdempotencyError::Serialization(e.to_string()).into())
                        }
                        Status::InProgress => {
                            Err(IdempotencyError::AlreadyInProgress { key }.into())
                        }
                    };
                }
            }
            attempt += 1;
            if attempt > MAX_RETRIES {
                return Err(IdempotencyError::InconsistentState { key }.into());
            }
        }

        match handler().await {
            Ok(response) => {
                let data = match serde_json::to_value(&response) {
                    Ok(value) => python_json(&value),
                    Err(error) => {
                        self.inner
                            .store
                            .delete(&key)
                            .await
                            .map_err(IdempotencyError::Persistence)?;
                        return Err(IdempotencyError::Serialization(error.to_string()).into());
                    }
                };
                let now_ms = (self.inner.clock)();
                let completed = DataRecord {
                    key,
                    status: Status::Completed,
                    expiration: now_ms / 1000 + expires_after,
                    in_progress_expiration: None,
                    data: Some(data),
                    validation,
                };
                self.inner
                    .store
                    .update(&completed)
                    .await
                    .map_err(IdempotencyError::Persistence)?;
                Ok(response)
            }
            Err(error) => {
                self.inner
                    .store
                    .delete(&key)
                    .await
                    .map_err(IdempotencyError::Persistence)?;
                Err(RunError::Handler(error))
            }
        }
    }
}
