use std::collections::HashSet;
use std::fmt::Display;
use std::future::Future;

use futures_util::stream::{self, StreamExt};

use crate::records::{BatchItemFailure, BatchRecord, BatchResponse};

/// Why a batch could not produce a partial response.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum BatchError {
    /// Every record failed, so the whole batch fails and Lambda retries it, like Powertools.
    /// Turn this off with `raise_on_entire_batch_failure(false)`.
    #[error("all {count} records failed; first error: {first_error}")]
    AllRecordsFailed {
        /// How many records failed.
        count: usize,
        /// The first record's error.
        first_error: String,
    },
    /// A record failed but has no identifier to report, so the batch fails as a whole rather
    /// than lose it.
    #[error("record {index} failed and has no identifier to report")]
    MissingIdentifier {
        /// Position of the record in the batch.
        index: usize,
    },
}

enum Outcome {
    Success,
    Failure(String),
    Skipped,
}

fn build_response<R: BatchRecord>(
    records: &[R],
    outcomes: &[Outcome],
    raise_on_entire_batch_failure: bool,
) -> Result<BatchResponse, BatchError> {
    let mut failures = Vec::new();
    let mut first_error = None;
    for (index, (record, outcome)) in records.iter().zip(outcomes).enumerate() {
        let error = match outcome {
            Outcome::Success => continue,
            Outcome::Failure(error) => error.as_str(),
            Outcome::Skipped => "skipped after an earlier failure",
        };
        first_error.get_or_insert_with(|| error.to_string());
        let Some(id) = record.item_identifier() else {
            return Err(BatchError::MissingIdentifier { index });
        };
        failures.push(BatchItemFailure {
            item_identifier: id.to_string(),
        });
    }
    if raise_on_entire_batch_failure && !records.is_empty() && failures.len() == records.len() {
        return Err(BatchError::AllRecordsFailed {
            count: failures.len(),
            first_error: first_error.unwrap_or_default(),
        });
    }
    Ok(BatchResponse {
        batch_item_failures: failures,
    })
}

fn log_failure<R: BatchRecord>(record: &R, error: &str) {
    tracing::warn!(
        item_identifier = record.item_identifier().unwrap_or("unknown"),
        error,
        "batch record failed"
    );
}

/// Runs a handler on each record of an SQS, Kinesis or DynamoDB Streams batch and returns the
/// partial batch response, like Powertools' `BatchProcessor` with `process_partial_response`.
/// Only the records whose handler failed are retried.
///
/// Turn on `ReportBatchItemFailures` on the event source mapping, or Lambda ignores the
/// response and a single failure retries the whole batch.
///
/// ```
/// use powertools_batch::{BatchProcessor, SqsEvent};
///
/// # async fn run(event: SqsEvent) -> Result<(), powertools_batch::BatchError> {
/// let response = BatchProcessor::new()
///     .process(event.records, |record| async move {
///         let body = record.body.unwrap_or_default();
///         if body.is_empty() {
///             return Err("empty message");
///         }
///         Ok(())
///     })
///     .await?;
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, Copy)]
pub struct BatchProcessor {
    concurrency: usize,
    raise_on_entire_batch_failure: bool,
}

impl Default for BatchProcessor {
    fn default() -> Self {
        Self {
            concurrency: 1,
            raise_on_entire_batch_failure: true,
        }
    }
}

impl BatchProcessor {
    /// One record at a time; the whole batch fails when every record fails.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Processes up to `limit` records at once, like Powertools' `AsyncBatchProcessor`. Keep
    /// it at 1 for Kinesis and DynamoDB Streams when order matters.
    #[must_use]
    pub fn with_concurrency(mut self, limit: usize) -> Self {
        self.concurrency = limit.max(1);
        self
    }

    /// Whether a batch where every record failed returns [`BatchError::AllRecordsFailed`]
    /// (default) or a response that lists every record.
    #[must_use]
    pub fn raise_on_entire_batch_failure(mut self, raise: bool) -> Self {
        self.raise_on_entire_batch_failure = raise;
        self
    }

    /// Runs `handler` on every record and builds the partial batch response.
    ///
    /// # Errors
    ///
    /// [`BatchError::AllRecordsFailed`] or [`BatchError::MissingIdentifier`].
    pub async fn process<R, F, Fut, E>(
        &self,
        records: Vec<R>,
        handler: F,
    ) -> Result<BatchResponse, BatchError>
    where
        R: BatchRecord + Clone,
        F: Fn(R) -> Fut,
        Fut: Future<Output = Result<(), E>>,
        E: Display,
    {
        let handler = &handler;
        let mut indexed: Vec<(usize, Outcome)> = stream::iter(records.iter().cloned().enumerate())
            .map(|(index, record)| async move {
                match handler(record).await {
                    Ok(()) => (index, Outcome::Success),
                    Err(error) => (index, Outcome::Failure(error.to_string())),
                }
            })
            .buffer_unordered(self.concurrency)
            .collect()
            .await;
        indexed.sort_by_key(|(index, _)| *index);
        let outcomes: Vec<Outcome> = indexed.into_iter().map(|(_, outcome)| outcome).collect();
        for (record, outcome) in records.iter().zip(&outcomes) {
            if let Outcome::Failure(error) = outcome {
                log_failure(record, error);
            }
        }
        build_response(&records, &outcomes, self.raise_on_entire_batch_failure)
    }
}

/// Processes SQS FIFO messages in order, like Powertools' `SqsFifoPartialProcessor`: after a
/// failure, the remaining messages are not run and are reported as failed, so their order is
/// kept. With [`skip_group_on_error`](Self::skip_group_on_error), only the later messages of the
/// failed message group are held back.
#[derive(Debug, Clone, Copy)]
pub struct SqsFifoProcessor {
    skip_group_on_error: bool,
    raise_on_entire_batch_failure: bool,
}

impl Default for SqsFifoProcessor {
    fn default() -> Self {
        Self {
            skip_group_on_error: false,
            raise_on_entire_batch_failure: true,
        }
    }
}

impl SqsFifoProcessor {
    /// Stops at the first failure.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Holds back only the later messages of a group that failed and keeps processing the
    /// other groups.
    #[must_use]
    pub fn skip_group_on_error(mut self, skip: bool) -> Self {
        self.skip_group_on_error = skip;
        self
    }

    /// Same as [`BatchProcessor::raise_on_entire_batch_failure`].
    #[must_use]
    pub fn raise_on_entire_batch_failure(mut self, raise: bool) -> Self {
        self.raise_on_entire_batch_failure = raise;
        self
    }

    /// Runs `handler` on each message in order and builds the partial batch response.
    ///
    /// # Errors
    ///
    /// [`BatchError::AllRecordsFailed`] or [`BatchError::MissingIdentifier`].
    pub async fn process<R, F, Fut, E>(
        &self,
        records: Vec<R>,
        handler: F,
    ) -> Result<BatchResponse, BatchError>
    where
        R: BatchRecord + Clone,
        F: Fn(R) -> Fut,
        Fut: Future<Output = Result<(), E>>,
        E: Display,
    {
        let mut outcomes = Vec::with_capacity(records.len());
        let mut stopped = false;
        let mut failed_groups: HashSet<Option<String>> = HashSet::new();
        for record in &records {
            let group = record.message_group_id().map(str::to_string);
            let hold = if self.skip_group_on_error {
                failed_groups.contains(&group)
            } else {
                stopped
            };
            if hold {
                outcomes.push(Outcome::Skipped);
                continue;
            }
            match handler(record.clone()).await {
                Ok(()) => outcomes.push(Outcome::Success),
                Err(error) => {
                    let error = error.to_string();
                    log_failure(record, &error);
                    outcomes.push(Outcome::Failure(error));
                    stopped = true;
                    failed_groups.insert(group);
                }
            }
        }
        build_response(&records, &outcomes, self.raise_on_entire_batch_failure)
    }
}
