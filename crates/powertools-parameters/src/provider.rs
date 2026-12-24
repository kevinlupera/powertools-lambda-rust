use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;

use crate::error::ParametersError;

/// Default cache time, like Powertools.
pub const DEFAULT_MAX_AGE: Duration = Duration::from_secs(5);

/// What a source needs to know to fetch a value.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct FetchOptions {
    /// Decrypt `SecureString` parameters (SSM).
    pub decrypt: bool,
    /// Include parameters below sub-paths when reading several (SSM).
    pub recursive: bool,
}

/// A place parameters come from. Implemented by the AWS sources behind features, and by
/// [`MemoryStore`] for tests; implement it for anything else.
pub trait ParameterStore: Send + Sync + 'static {
    /// Reads one value.
    fn fetch(
        &self,
        name: &str,
        options: FetchOptions,
    ) -> impl Future<Output = Result<String, ParametersError>> + Send;

    /// Reads every value under `path`, keyed by the name relative to `path`.
    fn fetch_multiple(
        &self,
        path: &str,
        options: FetchOptions,
    ) -> impl Future<Output = Result<HashMap<String, String>, ParametersError>> + Send {
        let _ = (path, options);
        std::future::ready(Err(ParametersError::Unsupported(
            "this parameter source cannot read several values at once".into(),
        )))
    }
}

/// Options for one read, like the keyword arguments of Powertools' `get_parameter`.
///
/// ```
/// use powertools_parameters::GetOptions;
/// use std::time::Duration;
///
/// let options = GetOptions::new().max_age(Duration::from_secs(60)).decrypt(true);
/// ```
#[derive(Debug, Clone, Copy, Default)]
pub struct GetOptions {
    max_age: Option<Duration>,
    force_fetch: bool,
    decrypt: Option<bool>,
    recursive: bool,
}

impl GetOptions {
    /// Provider defaults.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// How long this value stays cached.
    #[must_use]
    pub fn max_age(mut self, max_age: Duration) -> Self {
        self.max_age = Some(max_age);
        self
    }

    /// Skips the cache and reads the source now (the new value is cached).
    #[must_use]
    pub fn force_fetch(mut self, force: bool) -> Self {
        self.force_fetch = force;
        self
    }

    /// Decrypts `SecureString` SSM parameters, overriding `POWERTOOLS_PARAMETERS_SSM_DECRYPT`.
    #[must_use]
    pub fn decrypt(mut self, decrypt: bool) -> Self {
        self.decrypt = Some(decrypt);
        self
    }

    /// With [`Provider::get_multiple_with`], includes parameters below sub-paths.
    #[must_use]
    pub fn recursive(mut self, recursive: bool) -> Self {
        self.recursive = recursive;
        self
    }
}

#[derive(Clone)]
enum Cached {
    One(String),
    Many(HashMap<String, String>),
}

type Clock = Arc<dyn Fn() -> Duration + Send + Sync>;

fn monotonic() -> Duration {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed()
}

struct Inner<S> {
    store: S,
    max_age: Duration,
    decrypt: bool,
    clock: Clock,
    cache: Mutex<HashMap<String, (Cached, Duration)>>,
}

/// Reads parameters from a [`ParameterStore`] and keeps them in memory for `max_age`, like the
/// Powertools parameters providers. Create one per source, outside the handler, so the cache
/// lives across invocations. Clones share the cache.
///
/// ```
/// use powertools_parameters::{MemoryStore, Provider};
///
/// # async fn run() -> Result<(), powertools_parameters::ParametersError> {
/// let store = MemoryStore::new().with("/app/table", "orders");
/// let params = Provider::new(store);
/// assert_eq!(params.get("/app/table").await?, "orders");
/// # Ok(())
/// # }
/// ```
pub struct Provider<S> {
    inner: Arc<Inner<S>>,
}

impl<S> Clone for Provider<S> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<S> fmt::Debug for Provider<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Provider")
            .field("max_age", &self.inner.max_age)
            .field("decrypt", &self.inner.decrypt)
            .finish_non_exhaustive()
    }
}

fn flag(value: Option<String>) -> bool {
    value.is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "true" | "1" | "yes" | "on"
        )
    })
}

impl<S: ParameterStore> Provider<S> {
    /// Reads `POWERTOOLS_PARAMETERS_MAX_AGE` (seconds, default 5) and
    /// `POWERTOOLS_PARAMETERS_SSM_DECRYPT` (default `false`) from the environment.
    #[must_use]
    pub fn new(store: S) -> Self {
        Self::from_lookup(store, |key| std::env::var(key).ok())
    }

    /// Same as [`new`](Self::new), reading values through `lookup`.
    #[must_use]
    pub fn from_lookup(store: S, lookup: impl Fn(&str) -> Option<String>) -> Self {
        let max_age = lookup("POWERTOOLS_PARAMETERS_MAX_AGE")
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v >= 0.0)
            .map_or(DEFAULT_MAX_AGE, Duration::from_secs_f64);
        Self {
            inner: Arc::new(Inner {
                store,
                max_age,
                decrypt: flag(lookup("POWERTOOLS_PARAMETERS_SSM_DECRYPT")),
                clock: Arc::new(monotonic),
                cache: Mutex::new(HashMap::new()),
            }),
        }
    }

    fn rebuild(self, change: impl FnOnce(&mut Inner<S>)) -> Self
    where
        S: Clone,
    {
        let mut inner = match Arc::try_unwrap(self.inner) {
            Ok(inner) => inner,
            Err(shared) => Inner {
                store: shared.store.clone(),
                max_age: shared.max_age,
                decrypt: shared.decrypt,
                clock: Arc::clone(&shared.clock),
                cache: Mutex::new(HashMap::new()),
            },
        };
        change(&mut inner);
        Self {
            inner: Arc::new(inner),
        }
    }

    /// Default cache time for every read.
    #[must_use]
    pub fn with_max_age(self, max_age: Duration) -> Self
    where
        S: Clone,
    {
        self.rebuild(|inner| inner.max_age = max_age)
    }

    /// Reads time from `clock` (any monotonic duration), for tests.
    #[must_use]
    pub fn with_clock(self, clock: impl Fn() -> Duration + Send + Sync + 'static) -> Self
    where
        S: Clone,
    {
        self.rebuild(|inner| inner.clock = Arc::new(clock))
    }

    /// The underlying source.
    #[must_use]
    pub fn store(&self) -> &S {
        &self.inner.store
    }

    /// Forgets every cached value.
    pub fn clear_cache(&self) {
        self.inner
            .cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    fn fetch_options(&self, options: &GetOptions) -> FetchOptions {
        FetchOptions {
            decrypt: options.decrypt.unwrap_or(self.inner.decrypt),
            recursive: options.recursive,
        }
    }

    fn cached(&self, key: &str, options: &GetOptions) -> Option<Cached> {
        if options.force_fetch {
            return None;
        }
        let now = (self.inner.clock)();
        let cache = self
            .inner
            .cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        cache
            .get(key)
            .filter(|(_, expires)| *expires > now)
            .map(|(value, _)| value.clone())
    }

    fn remember(&self, key: String, value: Cached, options: &GetOptions) {
        let max_age = options.max_age.unwrap_or(self.inner.max_age);
        if max_age.is_zero() {
            return;
        }
        let expires = (self.inner.clock)() + max_age;
        self.inner
            .cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, (value, expires));
    }

    /// Reads one value, from the cache while it is fresh.
    ///
    /// # Errors
    ///
    /// [`ParametersError::NotFound`] or the source's error.
    pub async fn get(&self, name: &str) -> Result<String, ParametersError> {
        self.get_with(name, &GetOptions::new()).await
    }

    /// Reads one value with per-call options.
    ///
    /// # Errors
    ///
    /// [`ParametersError::NotFound`] or the source's error.
    pub async fn get_with(
        &self,
        name: &str,
        options: &GetOptions,
    ) -> Result<String, ParametersError> {
        let fetch = self.fetch_options(options);
        let key = format!("one:{}:{name}", u8::from(fetch.decrypt));
        if let Some(Cached::One(value)) = self.cached(&key, options) {
            return Ok(value);
        }
        let value = self.inner.store.fetch(name, fetch).await?;
        self.remember(key, Cached::One(value.clone()), options);
        Ok(value)
    }

    /// Reads one value and parses it as JSON, like Powertools' `transform="json"`.
    ///
    /// # Errors
    ///
    /// [`ParametersError::Transform`] when the value is not JSON for `T`, or the read's error.
    pub async fn get_json<T: DeserializeOwned>(&self, name: &str) -> Result<T, ParametersError> {
        self.get_json_with(name, &GetOptions::new()).await
    }

    /// [`get_json`](Self::get_json) with per-call options.
    ///
    /// # Errors
    ///
    /// [`ParametersError::Transform`] when the value is not JSON for `T`, or the read's error.
    pub async fn get_json_with<T: DeserializeOwned>(
        &self,
        name: &str,
        options: &GetOptions,
    ) -> Result<T, ParametersError> {
        let value = self.get_with(name, options).await?;
        serde_json::from_str(&value).map_err(|error| ParametersError::Transform {
            name: name.to_string(),
            reason: error.to_string(),
        })
    }

    /// Reads every value under `path`, keyed by the name relative to `path`.
    ///
    /// # Errors
    ///
    /// The source's error, or [`ParametersError::Unsupported`].
    pub async fn get_multiple(
        &self,
        path: &str,
    ) -> Result<HashMap<String, String>, ParametersError> {
        self.get_multiple_with(path, &GetOptions::new()).await
    }

    /// [`get_multiple`](Self::get_multiple) with per-call options.
    ///
    /// # Errors
    ///
    /// The source's error, or [`ParametersError::Unsupported`].
    pub async fn get_multiple_with(
        &self,
        path: &str,
        options: &GetOptions,
    ) -> Result<HashMap<String, String>, ParametersError> {
        let fetch = self.fetch_options(options);
        let key = format!(
            "many:{}:{}:{path}",
            u8::from(fetch.decrypt),
            u8::from(fetch.recursive)
        );
        if let Some(Cached::Many(values)) = self.cached(&key, options) {
            return Ok(values);
        }
        let values = self.inner.store.fetch_multiple(path, fetch).await?;
        self.remember(key, Cached::Many(values.clone()), options);
        Ok(values)
    }
}

/// Keeps parameters in memory and counts reads. Use it in tests instead of an AWS source.
#[derive(Debug, Clone, Default)]
pub struct MemoryStore {
    values: Arc<Mutex<HashMap<String, String>>>,
    reads: Arc<std::sync::atomic::AtomicUsize>,
}

impl MemoryStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds or replaces a value.
    #[must_use]
    pub fn with(self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.set(name, value);
        self
    }

    /// Adds or replaces a value in place.
    pub fn set(&self, name: impl Into<String>, value: impl Into<String>) {
        self.values
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(name.into(), value.into());
    }

    /// How many times the provider read from this store.
    #[must_use]
    pub fn reads(&self) -> usize {
        self.reads.load(std::sync::atomic::Ordering::Relaxed)
    }
}

impl ParameterStore for MemoryStore {
    fn fetch(
        &self,
        name: &str,
        _options: FetchOptions,
    ) -> impl Future<Output = Result<String, ParametersError>> + Send {
        self.reads
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let value = self
            .values
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(name)
            .cloned()
            .ok_or_else(|| ParametersError::NotFound {
                name: name.to_string(),
            });
        std::future::ready(value)
    }

    fn fetch_multiple(
        &self,
        path: &str,
        options: FetchOptions,
    ) -> impl Future<Output = Result<HashMap<String, String>, ParametersError>> + Send {
        self.reads
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let prefix = format!("{}/", path.trim_end_matches('/'));
        let values = self
            .values
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter_map(|(name, value)| {
                let rest = name.strip_prefix(&prefix)?;
                (options.recursive || !rest.contains('/'))
                    .then(|| (rest.to_string(), value.clone()))
            })
            .collect();
        std::future::ready(Ok(values))
    }
}
