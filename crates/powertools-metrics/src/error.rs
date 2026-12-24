/// Errors returned by the metrics utility.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum MetricsError {
    /// No namespace was set with `POWERTOOLS_METRICS_NAMESPACE` or
    /// [`Metrics::with_namespace`](crate::Metrics::with_namespace).
    #[error("metrics namespace is missing: set POWERTOOLS_METRICS_NAMESPACE")]
    MissingNamespace,
    /// A namespace, metric name or dimension does not follow the Embedded Metric Format rules.
    #[error("invalid {kind} {value:?}: {reason}")]
    Invalid {
        /// What was invalid: `namespace`, `metric name`, `dimension name` or `dimension value`.
        kind: &'static str,
        /// The value that was rejected.
        value: String,
        /// Why it was rejected.
        reason: &'static str,
    },
    /// More than 30 dimensions (including `service` and default dimensions) in one metric set.
    #[error("too many dimensions: {count} (CloudWatch allows at most {max})")]
    TooManyDimensions {
        /// How many dimensions the metric set would have.
        count: usize,
        /// The CloudWatch limit.
        max: usize,
    },
    /// The same metric name was added with two different units in one flush.
    #[error("metric {name:?} was added as {existing} and as {new}")]
    UnitConflict {
        /// Metric name.
        name: String,
        /// Unit used first.
        existing: crate::Unit,
        /// Unit used now.
        new: crate::Unit,
    },
    /// Writing the metrics to the output failed.
    #[error("could not write metrics: {0}")]
    Write(#[from] std::io::Error),
}
