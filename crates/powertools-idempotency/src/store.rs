use std::collections::HashMap;
use std::error::Error as StdError;
use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};

use crate::record::{DataRecord, Status};

/// Error from a persistence store.
pub type StoreError = Box<dyn StdError + Send + Sync>;

/// Result of trying to lock a key.
#[derive(Debug, Clone, PartialEq)]
pub enum PutOutcome {
    /// The record was saved as in progress: run the handler.
    Saved,
    /// A live record already holds the key. `None` when the store could not return it.
    Exists(Option<DataRecord>),
}

/// Where idempotency records live. [`MemoryStore`] for tests and local runs;
/// `DynamoDbStore` (feature `dynamodb`) in AWS. Implement it for another database.
pub trait PersistenceStore: Send + Sync + 'static {
    /// Saves `record` (in progress) only if no record holds its key, the stored one has
    /// expired, or it is in progress past its `in_progress_expiration`. `now_ms` is the current
    /// time in milliseconds since the Unix epoch.
    fn put_in_progress(
        &self,
        record: &DataRecord,
        now_ms: u64,
    ) -> impl Future<Output = Result<PutOutcome, StoreError>> + Send;

    /// Reads the record for `key`.
    fn get(&self, key: &str)
    -> impl Future<Output = Result<Option<DataRecord>, StoreError>> + Send;

    /// Overwrites the record with its completed version.
    fn update(&self, record: &DataRecord) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Deletes the record for `key`.
    fn delete(&self, key: &str) -> impl Future<Output = Result<(), StoreError>> + Send;
}

/// Keeps records in process memory. Clones share the records. Useful in tests, and for local
/// runs; in Lambda each execution environment would have its own copy, so use DynamoDB.
#[derive(Debug, Clone, Default)]
pub struct MemoryStore {
    records: Arc<Mutex<HashMap<String, DataRecord>>>,
}

impl MemoryStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Every record, in no particular order.
    #[must_use]
    pub fn records(&self) -> Vec<DataRecord> {
        self.records
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .cloned()
            .collect()
    }
}

impl MemoryStore {
    fn lock_key(&self, record: &DataRecord, now_ms: u64) -> PutOutcome {
        let mut records = self.records.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(existing) = records.get(&record.key) {
            let in_progress_expired = existing.status == Status::InProgress
                && existing
                    .in_progress_expiration
                    .is_some_and(|deadline| deadline < now_ms);
            if existing.expiration >= now_ms / 1000 && !in_progress_expired {
                return PutOutcome::Exists(Some(existing.clone()));
            }
        }
        records.insert(record.key.clone(), record.clone());
        PutOutcome::Saved
    }
}

impl PersistenceStore for MemoryStore {
    fn put_in_progress(
        &self,
        record: &DataRecord,
        now_ms: u64,
    ) -> impl Future<Output = Result<PutOutcome, StoreError>> + Send {
        std::future::ready(Ok(self.lock_key(record, now_ms)))
    }

    fn get(
        &self,
        key: &str,
    ) -> impl Future<Output = Result<Option<DataRecord>, StoreError>> + Send {
        let record = self
            .records
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .cloned();
        std::future::ready(Ok(record))
    }

    fn update(&self, record: &DataRecord) -> impl Future<Output = Result<(), StoreError>> + Send {
        self.records
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(record.key.clone(), record.clone());
        std::future::ready(Ok(()))
    }

    fn delete(&self, key: &str) -> impl Future<Output = Result<(), StoreError>> + Send {
        self.records
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(key);
        std::future::ready(Ok(()))
    }
}
