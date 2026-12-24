use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use powertools_common::{Invocation, InvocationHook};
use tracing_subscriber::Layer;
use tracing_subscriber::filter::{Filtered, LevelFilter};

use crate::emitter::{Emitter, UdpEmitter};
use crate::header::TraceContext;
use crate::layer::XRayLayer;

pub(crate) type Clock = Arc<dyn Fn() -> f64 + Send + Sync>;

/// State of one invocation, keyed by request id, shared by the hook and the layer.
#[derive(Debug, Default)]
pub(crate) struct InvocationState {
    pub(crate) context: Option<TraceContext>,
    pub(crate) error: Option<String>,
}

pub(crate) struct Shared {
    pub(crate) enabled: bool,
    /// `POWERTOOLS_TRACE_DISABLED` was set.
    pub(crate) disabled: bool,
    pub(crate) service: Option<String>,
    pub(crate) capture_error: bool,
    pub(crate) emitter: Box<dyn Emitter>,
    pub(crate) clock: Clock,
    pub(crate) invocations: Mutex<HashMap<String, InvocationState>>,
}

impl Shared {
    pub(crate) fn invocations(&self) -> MutexGuard<'_, HashMap<String, InvocationState>> {
        self.invocations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

fn now_seconds() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

fn flag(value: Option<String>, default: bool) -> bool {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("true" | "1" | "yes" | "on") => true,
        Some("false" | "0" | "no" | "off") => false,
        _ => default,
    }
}

/// Sends AWS X-Ray subsegments for each invocation, like the Powertools for AWS Lambda tracer.
///
/// It has two halves that share state:
///
/// - [`Tracer::layer`]: a `tracing-subscriber` layer that turns spans into X-Ray subsegments.
///   The invocation becomes a `## handler` subsegment with the `ColdStart` and `Service`
///   annotations; each `#[tracing::instrument]` span inside it becomes a `## <name>` subsegment.
/// - The tracer itself: an [`InvocationHook`] for
///   [`PowertoolsLayer::with_hook`](powertools_common::PowertoolsLayer::with_hook), which reads the
///   trace header of each invocation and records handler errors.
///
/// Subsegments go to the X-Ray daemon that Lambda runs when active tracing is on. Outside
/// Lambda, without `AWS_XRAY_DAEMON_ADDRESS`, or with `POWERTOOLS_TRACE_DISABLED=true`, the
/// tracer does nothing. Only sampled traces are sent.
///
/// ```
/// use powertools_tracer::{MemoryEmitter, Tracer};
///
/// let tracer = Tracer::from_lookup(|key| match key {
///     "POWERTOOLS_SERVICE_NAME" => Some("payments".into()),
///     "AWS_LAMBDA_FUNCTION_NAME" => Some("payments-fn".into()),
///     "AWS_XRAY_DAEMON_ADDRESS" => Some("127.0.0.1:2000".into()),
///     _ => None,
/// })
/// .with_emitter(MemoryEmitter::new());
/// assert!(tracer.is_enabled());
/// ```
#[derive(Clone)]
pub struct Tracer {
    shared: Arc<Shared>,
}

impl fmt::Debug for Tracer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tracer")
            .field("enabled", &self.shared.enabled)
            .field("service", &self.shared.service)
            .field("capture_error", &self.shared.capture_error)
            .finish_non_exhaustive()
    }
}

/// A sink that drops everything, used when tracing is off.
struct NoEmitter;

impl Emitter for NoEmitter {
    fn emit(&self, _document: &serde_json::Value) {}
}

impl Tracer {
    /// Reads the configuration from the environment.
    ///
    /// | Variable | Meaning | Default |
    /// | --- | --- | --- |
    /// | `POWERTOOLS_SERVICE_NAME` | `Service` annotation and metadata namespace | none |
    /// | `POWERTOOLS_TRACE_DISABLED` | `true` turns tracing off | `false` |
    /// | `POWERTOOLS_TRACER_CAPTURE_ERROR` | Record handler errors as metadata | `true` |
    /// | `AWS_XRAY_DAEMON_ADDRESS` | Daemon address, set by Lambda | none (tracing off) |
    #[must_use]
    pub fn from_env() -> Self {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    /// Same as [`from_env`](Self::from_env), reading values through `lookup`.
    #[must_use]
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Self {
        let disabled = flag(lookup("POWERTOOLS_TRACE_DISABLED"), false);
        let in_lambda = lookup("AWS_LAMBDA_FUNCTION_NAME").is_some_and(|v| !v.trim().is_empty());
        let emitter: Option<Box<dyn Emitter>> = lookup("AWS_XRAY_DAEMON_ADDRESS")
            .as_deref()
            .and_then(UdpEmitter::udp_address)
            .and_then(|address| UdpEmitter::new(address).ok())
            .map(|emitter| Box::new(emitter) as Box<dyn Emitter>);
        let enabled = !disabled && in_lambda && emitter.is_some();
        Self {
            shared: Arc::new(Shared {
                enabled,
                disabled,
                service: lookup("POWERTOOLS_SERVICE_NAME")
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty()),
                capture_error: flag(lookup("POWERTOOLS_TRACER_CAPTURE_ERROR"), true),
                emitter: emitter.unwrap_or_else(|| Box::new(NoEmitter)),
                clock: Arc::new(now_seconds),
                invocations: Mutex::new(HashMap::new()),
            }),
        }
    }

    fn rebuild(self, change: impl FnOnce(&mut Shared)) -> Self {
        let mut shared = match Arc::try_unwrap(self.shared) {
            Ok(shared) => shared,
            Err(shared) => Shared {
                enabled: shared.enabled,
                disabled: shared.disabled,
                service: shared.service.clone(),
                capture_error: shared.capture_error,
                emitter: Box::new(NoEmitter),
                clock: Arc::clone(&shared.clock),
                invocations: Mutex::new(HashMap::new()),
            },
        };
        change(&mut shared);
        Self {
            shared: Arc::new(shared),
        }
    }

    /// Sends subsegments to `emitter` instead of the X-Ray daemon, and turns tracing on unless
    /// `POWERTOOLS_TRACE_DISABLED` is set. Use [`MemoryEmitter`](crate::MemoryEmitter) in tests.
    #[must_use]
    pub fn with_emitter(self, emitter: impl Emitter) -> Self {
        self.rebuild(|shared| {
            shared.emitter = Box::new(emitter);
            shared.enabled = !shared.disabled;
        })
    }

    /// Overrides the service name.
    #[must_use]
    pub fn with_service(self, service: impl Into<String>) -> Self {
        let service = Some(service.into()).filter(|s| !s.trim().is_empty());
        self.rebuild(|shared| shared.service = service)
    }

    /// Records handler errors as metadata (`true` by default), like
    /// `POWERTOOLS_TRACER_CAPTURE_ERROR`.
    #[must_use]
    pub fn with_capture_error(self, capture: bool) -> Self {
        self.rebuild(|shared| shared.capture_error = capture)
    }

    /// Takes start and end times (seconds since the Unix epoch) from `clock`.
    #[must_use]
    pub fn with_clock(self, clock: impl Fn() -> f64 + Send + Sync + 'static) -> Self {
        self.rebuild(|shared| shared.clock = Arc::new(clock))
    }

    /// Whether subsegments are sent.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.shared.enabled
    }

    /// The `tracing-subscriber` layer that turns spans into subsegments. Add it to your
    /// subscriber next to the logger. It only looks at spans of level `INFO` or more severe, and
    /// at nothing when tracing is off.
    #[must_use]
    pub fn layer<S>(&self) -> Filtered<XRayLayer, LevelFilter, S>
    where
        S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>,
    {
        let level = if self.shared.enabled {
            LevelFilter::INFO
        } else {
            LevelFilter::OFF
        };
        XRayLayer::new(Arc::clone(&self.shared)).with_filter(level)
    }
}

impl InvocationHook for Tracer {
    fn on_start(&self, invocation: &Invocation) {
        if !self.shared.enabled {
            return;
        }
        let context = invocation
            .xray_trace_header
            .as_deref()
            .and_then(TraceContext::parse)
            .filter(|ctx| ctx.sampled);
        self.shared.invocations().insert(
            invocation.request_id.clone(),
            InvocationState {
                context,
                error: None,
            },
        );
    }

    fn on_error(&self, invocation: &Invocation, error: &str) {
        if !self.shared.enabled {
            return;
        }
        if let Some(state) = self.shared.invocations().get_mut(&invocation.request_id) {
            state.error = Some(error.to_string());
        }
    }
}
