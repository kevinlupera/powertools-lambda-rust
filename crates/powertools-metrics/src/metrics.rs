use std::fmt;
use std::io::{self, Write};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use jiff::Timestamp;
use powertools_common::{Invocation, InvocationHook};
use serde_json::{Map, Value};

use crate::emf::{self, MetricEntry};
use crate::error::MetricsError;
use crate::unit::{Resolution, Unit};

/// Most metrics CloudWatch extracts from one EMF document.
pub const MAX_METRICS: usize = 100;
/// Most dimensions in one dimension set, `service` included.
pub const MAX_DIMENSIONS: usize = 30;
/// Most values one metric can carry in one EMF document.
pub const MAX_VALUES_PER_METRIC: usize = 100;
/// Name of the metric emitted on cold starts, as in Powertools.
pub const COLD_START_METRIC: &str = "ColdStart";

type Clock = Arc<dyn Fn() -> Timestamp + Send + Sync>;

#[derive(Default)]
struct State {
    metrics: Vec<MetricEntry>,
    dimensions: Vec<(String, String)>,
    default_dimensions: Vec<(String, String)>,
    metadata: Map<String, Value>,
}

struct Inner {
    namespace: String,
    service: Option<String>,
    function_name: Option<String>,
    disabled: bool,
    capture_cold_start: bool,
    clock: Clock,
    state: Mutex<State>,
    writer: Mutex<Box<dyn Write + Send>>,
}

/// Records custom metrics and writes them to standard output in CloudWatch Embedded Metric
/// Format (EMF), the same way Powertools for AWS Lambda does. CloudWatch turns those log lines
/// into metrics; no API call or extra latency is involved.
///
/// Create it once in `main`, register it on [`PowertoolsLayer`](powertools_common::PowertoolsLayer)
/// with `with_hook` so it is flushed after every invocation, and record metrics from the
/// handler through a clone. Clones share the same buffer.
///
/// ```
/// use powertools_metrics::{Metrics, Unit};
///
/// let metrics = Metrics::from_lookup(|key| match key {
///     "POWERTOOLS_METRICS_NAMESPACE" => Some("ServerlessAirline".into()),
///     "POWERTOOLS_SERVICE_NAME" => Some("booking".into()),
///     _ => None,
/// })?
/// .with_writer(std::io::sink());
///
/// metrics.add_metric("SuccessfulBooking", 1.0, Unit::Count)?;
/// metrics.add_dimension("environment", "prod")?;
/// metrics.add_metadata("booking_id", "b-123");
/// metrics.flush()?;
/// # Ok::<(), powertools_metrics::MetricsError>(())
/// ```
#[derive(Clone)]
pub struct Metrics {
    inner: Arc<Inner>,
}

impl fmt::Debug for Metrics {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Metrics")
            .field("namespace", &self.inner.namespace)
            .field("service", &self.inner.service)
            .field("disabled", &self.inner.disabled)
            .field("capture_cold_start", &self.inner.capture_cold_start)
            .finish_non_exhaustive()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic elsewhere must not stop metrics; the data is still consistent.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn is_true(value: Option<&str>) -> bool {
    matches!(
        value.map(str::trim).map(str::to_ascii_lowercase).as_deref(),
        Some("true" | "1" | "yes" | "on")
    )
}

fn non_blank(value: Option<String>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn validate(kind: &'static str, value: &str, max_len: usize) -> Result<(), MetricsError> {
    let invalid = |reason| MetricsError::Invalid {
        kind,
        value: value.to_string(),
        reason,
    };
    if value.trim().is_empty() {
        return Err(invalid("it is empty"));
    }
    if value.len() > max_len {
        return Err(invalid("it is too long"));
    }
    if !value.bytes().all(|b| (0x20..=0x7e).contains(&b)) {
        return Err(invalid("only printable ASCII characters are allowed"));
    }
    if kind == "dimension name" && value.starts_with(':') {
        return Err(invalid("it must not start with ':'"));
    }
    Ok(())
}

fn upsert(dimensions: &mut Vec<(String, String)>, name: &str, value: &str) {
    if let Some(slot) = dimensions.iter_mut().find(|(n, _)| n == name) {
        slot.1 = value.to_string();
    } else {
        dimensions.push((name.to_string(), value.to_string()));
    }
}

impl Metrics {
    /// Reads the configuration from the environment.
    ///
    /// | Variable | Meaning |
    /// | --- | --- |
    /// | `POWERTOOLS_METRICS_NAMESPACE` | CloudWatch namespace (required unless disabled) |
    /// | `POWERTOOLS_SERVICE_NAME` | Adds a `service` dimension to every metric |
    /// | `POWERTOOLS_METRICS_FUNCTION_NAME` | `function_name` dimension of the cold start metric |
    /// | `POWERTOOLS_METRICS_DISABLED` | `true` writes nothing |
    ///
    /// # Errors
    ///
    /// [`MetricsError::MissingNamespace`] or [`MetricsError::Invalid`] when the namespace is
    /// missing or invalid and metrics are not disabled.
    pub fn from_env() -> Result<Self, MetricsError> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    /// Same as [`from_env`](Self::from_env), reading values through `lookup`.
    ///
    /// # Errors
    ///
    /// See [`from_env`](Self::from_env).
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, MetricsError> {
        let disabled = is_true(lookup("POWERTOOLS_METRICS_DISABLED").as_deref());
        let namespace = non_blank(lookup("POWERTOOLS_METRICS_NAMESPACE"));
        let namespace = match namespace {
            Some(namespace) => {
                validate("namespace", &namespace, 255)?;
                namespace
            }
            None if disabled => String::new(),
            None => return Err(MetricsError::MissingNamespace),
        };
        let service = non_blank(lookup("POWERTOOLS_SERVICE_NAME"));
        if let Some(service) = &service {
            validate("dimension value", service, 1024)?;
        }
        Ok(Self {
            inner: Arc::new(Inner {
                namespace,
                service,
                function_name: non_blank(lookup("POWERTOOLS_METRICS_FUNCTION_NAME")),
                disabled,
                capture_cold_start: false,
                clock: Arc::new(Timestamp::now),
                state: Mutex::new(State::default()),
                writer: Mutex::new(Box::new(io::stdout())),
            }),
        })
    }

    fn rebuild(self, change: impl FnOnce(&mut Inner)) -> Self {
        let mut inner = match Arc::try_unwrap(self.inner) {
            Ok(inner) => inner,
            Err(shared) => Inner {
                namespace: shared.namespace.clone(),
                service: shared.service.clone(),
                function_name: shared.function_name.clone(),
                disabled: shared.disabled,
                capture_cold_start: shared.capture_cold_start,
                clock: Arc::clone(&shared.clock),
                state: Mutex::new(State::default()),
                writer: Mutex::new(Box::new(io::stdout())),
            },
        };
        change(&mut inner);
        Self {
            inner: Arc::new(inner),
        }
    }

    /// Overrides the namespace.
    ///
    /// # Errors
    ///
    /// [`MetricsError::Invalid`] when the namespace is not 1 to 255 printable ASCII characters.
    pub fn with_namespace(self, namespace: impl Into<String>) -> Result<Self, MetricsError> {
        let namespace = namespace.into();
        validate("namespace", &namespace, 255)?;
        Ok(self.rebuild(|inner| inner.namespace = namespace))
    }

    /// Overrides the `service` dimension.
    #[must_use]
    pub fn with_service(self, service: impl Into<String>) -> Self {
        let service = non_blank(Some(service.into()));
        self.rebuild(|inner| inner.service = service)
    }

    /// Emits a `ColdStart` metric (unit `Count`, dimensions `function_name` and `service`) in its
    /// own document on the first invocation of each execution environment, like Powertools'
    /// `capture_cold_start_metric`.
    #[must_use]
    pub fn with_cold_start_metric(self, capture: bool) -> Self {
        self.rebuild(|inner| inner.capture_cold_start = capture)
    }

    /// Sends the EMF documents to `writer` instead of standard output.
    #[must_use]
    pub fn with_writer(self, writer: impl Write + Send + 'static) -> Self {
        self.rebuild(|inner| inner.writer = Mutex::new(Box::new(writer)))
    }

    /// Takes the EMF `Timestamp` from `clock` instead of the system time.
    #[must_use]
    pub fn with_clock(self, clock: impl Fn() -> Timestamp + Send + Sync + 'static) -> Self {
        self.rebuild(|inner| inner.clock = Arc::new(clock))
    }

    /// The CloudWatch namespace.
    #[must_use]
    pub fn namespace(&self) -> &str {
        &self.inner.namespace
    }

    /// Whether `POWERTOOLS_METRICS_DISABLED` turned metrics off.
    #[must_use]
    pub fn is_disabled(&self) -> bool {
        self.inner.disabled
    }

    /// Records one value of a standard-resolution metric.
    ///
    /// Values of the same metric are grouped until the next flush. NaN and infinite values are
    /// skipped with a warning, as Powertools does. When 100 metrics, or 100 values of one
    /// metric, are buffered, they are flushed right away; dimensions and metadata stay for the
    /// rest of the invocation.
    ///
    /// # Errors
    ///
    /// [`MetricsError::Invalid`] for a bad name, [`MetricsError::UnitConflict`] when the metric
    /// was already added with another unit, [`MetricsError::Write`] if an early flush fails.
    pub fn add_metric(&self, name: &str, value: f64, unit: Unit) -> Result<(), MetricsError> {
        self.add_metric_with_resolution(name, value, unit, Resolution::Standard)
    }

    /// Same as [`add_metric`](Self::add_metric) with a chosen storage resolution.
    ///
    /// # Errors
    ///
    /// See [`add_metric`](Self::add_metric).
    pub fn add_metric_with_resolution(
        &self,
        name: &str,
        value: f64,
        unit: Unit,
        resolution: Resolution,
    ) -> Result<(), MetricsError> {
        validate("metric name", name, 255)?;
        if !value.is_finite() {
            tracing::warn!(
                metric = name,
                "skipping metric value that is not a finite number"
            );
            return Ok(());
        }
        let full = {
            let mut state = lock(&self.inner.state);
            let position = state.metrics.iter().position(|m| m.name == name);
            let entry = if let Some(position) = position {
                let existing = &mut state.metrics[position];
                if existing.unit != unit {
                    return Err(MetricsError::UnitConflict {
                        name: name.to_string(),
                        existing: existing.unit,
                        new: unit,
                    });
                }
                existing.values.push(value);
                existing
            } else {
                state.metrics.push(MetricEntry {
                    name: name.to_string(),
                    unit,
                    resolution,
                    values: vec![value],
                });
                let last = state.metrics.len() - 1;
                &mut state.metrics[last]
            };
            let values_full = entry.values.len() >= MAX_VALUES_PER_METRIC;
            values_full || state.metrics.len() >= MAX_METRICS
        };
        if full {
            self.write_metrics(false)?;
        }
        Ok(())
    }

    fn merged_dimensions(&self, state: &State) -> Vec<(String, String)> {
        let mut merged = Vec::new();
        if let Some(service) = &self.inner.service {
            merged.push(("service".to_string(), service.clone()));
        }
        for (name, value) in state.default_dimensions.iter().chain(&state.dimensions) {
            upsert(&mut merged, name, value);
        }
        merged
    }

    fn checked_dimension(name: &str, value: &str) -> Result<bool, MetricsError> {
        validate("dimension name", name, 250)?;
        if value.trim().is_empty() {
            tracing::warn!(dimension = name, "skipping dimension with an empty value");
            return Ok(false);
        }
        validate("dimension value", value, 1024)?;
        Ok(true)
    }

    fn add_to(
        &self,
        name: &str,
        value: &str,
        pick: fn(&mut State) -> &mut Vec<(String, String)>,
    ) -> Result<(), MetricsError> {
        if !Self::checked_dimension(name, value)? {
            return Ok(());
        }
        let mut state = lock(&self.inner.state);
        let mut candidate = pick(&mut state).clone();
        upsert(&mut candidate, name, value);
        let previous = std::mem::replace(pick(&mut state), candidate);
        let count = self.merged_dimensions(&state).len();
        if count > MAX_DIMENSIONS {
            *pick(&mut state) = previous;
            return Err(MetricsError::TooManyDimensions {
                count,
                max: MAX_DIMENSIONS,
            });
        }
        Ok(())
    }

    /// Adds a dimension to the metrics of the current invocation. It is cleared on
    /// [`flush`](Self::flush). Empty values are skipped with a warning, as in Powertools.
    ///
    /// # Errors
    ///
    /// [`MetricsError::Invalid`] for a bad name or value, [`MetricsError::TooManyDimensions`]
    /// past 30 dimensions in total.
    pub fn add_dimension(&self, name: &str, value: &str) -> Result<(), MetricsError> {
        self.add_to(name, value, |state| &mut state.dimensions)
    }

    /// Adds a dimension to every metric of every invocation, until
    /// [`clear_default_dimensions`](Self::clear_default_dimensions).
    ///
    /// # Errors
    ///
    /// See [`add_dimension`](Self::add_dimension).
    pub fn set_default_dimension(&self, name: &str, value: &str) -> Result<(), MetricsError> {
        self.add_to(name, value, |state| &mut state.default_dimensions)
    }

    /// Removes every default dimension.
    pub fn clear_default_dimensions(&self) {
        lock(&self.inner.state).default_dimensions.clear();
    }

    /// Adds high-cardinality data (an order id, a user id) to the EMF document. It is searchable
    /// in CloudWatch Logs but is not a metric dimension. Cleared on [`flush`](Self::flush).
    pub fn add_metadata(&self, key: &str, value: impl Into<Value>) {
        lock(&self.inner.state)
            .metadata
            .insert(key.to_string(), value.into());
    }

    /// Writes the buffered metrics as EMF and clears metrics, dimensions and metadata.
    /// [`PowertoolsLayer`](powertools_common::PowertoolsLayer) calls it after each invocation
    /// when the metrics are registered as a hook. With nothing buffered, it logs a warning, like
    /// Powertools.
    ///
    /// # Errors
    ///
    /// [`MetricsError::Write`] when writing to the output fails.
    pub fn flush(&self) -> Result<(), MetricsError> {
        self.write_metrics(true)
    }

    fn write_metrics(&self, end_of_invocation: bool) -> Result<(), MetricsError> {
        let document = {
            let mut state = lock(&self.inner.state);
            let metrics = std::mem::take(&mut state.metrics);
            let dimensions = self.merged_dimensions(&state);
            let metadata = if end_of_invocation {
                state.dimensions.clear();
                std::mem::take(&mut state.metadata)
            } else {
                state.metadata.clone()
            };
            if metrics.is_empty() {
                if end_of_invocation && !self.inner.disabled {
                    tracing::warn!("No application metrics to publish");
                }
                return Ok(());
            }
            emf::document(
                &self.inner.namespace,
                (self.inner.clock)().as_millisecond(),
                &dimensions,
                &metrics,
                &metadata,
            )
        };
        self.write(&document)
    }

    fn write(&self, document: &Value) -> Result<(), MetricsError> {
        if self.inner.disabled {
            return Ok(());
        }
        let mut line = serde_json::to_vec(document).map_err(io::Error::from)?;
        line.push(b'\n');
        let mut writer = lock(&self.inner.writer);
        writer.write_all(&line)?;
        writer.flush()?;
        Ok(())
    }

    /// Writes one metric right away in its own document, with only the given dimensions (no
    /// `service`, default or invocation dimensions), like Powertools' `single_metric`.
    ///
    /// # Errors
    ///
    /// [`MetricsError::Invalid`], [`MetricsError::TooManyDimensions`] or
    /// [`MetricsError::Write`].
    pub fn single_metric(
        &self,
        name: &str,
        value: f64,
        unit: Unit,
        dimensions: &[(&str, &str)],
    ) -> Result<(), MetricsError> {
        validate("metric name", name, 255)?;
        if !value.is_finite() {
            tracing::warn!(
                metric = name,
                "skipping metric value that is not a finite number"
            );
            return Ok(());
        }
        let mut merged = Vec::new();
        for (dimension, dimension_value) in dimensions {
            if Self::checked_dimension(dimension, dimension_value)? {
                upsert(&mut merged, dimension, dimension_value);
            }
        }
        if merged.len() > MAX_DIMENSIONS {
            return Err(MetricsError::TooManyDimensions {
                count: merged.len(),
                max: MAX_DIMENSIONS,
            });
        }
        let metric = MetricEntry {
            name: name.to_string(),
            unit,
            resolution: Resolution::Standard,
            values: vec![value],
        };
        let document = emf::document(
            &self.inner.namespace,
            (self.inner.clock)().as_millisecond(),
            &merged,
            &[metric],
            &Map::new(),
        );
        self.write(&document)
    }

    fn cold_start_metric(&self, invocation: &Invocation) -> Result<(), MetricsError> {
        let function_name = self
            .inner
            .function_name
            .clone()
            .unwrap_or_else(|| invocation.function_name.clone());
        let mut dimensions = vec![("function_name", function_name.as_str())];
        if let Some(service) = &self.inner.service {
            dimensions.push(("service", service.as_str()));
        }
        self.single_metric(COLD_START_METRIC, 1.0, Unit::Count, &dimensions)
    }
}

impl InvocationHook for Metrics {
    fn on_start(&self, invocation: &Invocation) {
        if self.inner.capture_cold_start
            && invocation.cold_start
            && let Err(error) = self.cold_start_metric(invocation)
        {
            tracing::warn!(%error, "could not write the cold start metric");
        }
    }

    fn on_end(&self, _invocation: &Invocation) {
        if let Err(error) = self.flush() {
            tracing::warn!(%error, "could not flush metrics");
        }
    }
}
