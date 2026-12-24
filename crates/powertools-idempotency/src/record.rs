/// State of an idempotency record. Stored as the same strings Powertools uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// The handler is running.
    InProgress,
    /// The handler finished; `data` holds its response.
    Completed,
}

impl Status {
    /// `INPROGRESS` or `COMPLETED`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InProgress => "INPROGRESS",
            Self::Completed => "COMPLETED",
        }
    }

    /// Parses the stored string.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "INPROGRESS" => Some(Self::InProgress),
            "COMPLETED" => Some(Self::Completed),
            _ => None,
        }
    }
}

/// One idempotency record, the same fields Powertools stores.
#[derive(Debug, Clone, PartialEq)]
pub struct DataRecord {
    /// The idempotency key: `<function>.<handler>#<md5>`, or `<prefix>#<md5>`.
    pub key: String,
    /// Current state.
    pub status: Status,
    /// When the record stops counting, in seconds since the Unix epoch. Also the DynamoDB TTL.
    pub expiration: u64,
    /// While in progress: when the invocation's deadline passes, in milliseconds since the Unix
    /// epoch. A record still in progress after that is treated as abandoned.
    pub in_progress_expiration: Option<u64>,
    /// The handler's response as JSON text, once completed.
    pub data: Option<String>,
    /// md5 of the fields picked by `payload_validation_jmespath`, when configured.
    pub validation: Option<String>,
}

impl DataRecord {
    /// Whether the record no longer blocks or answers new calls at `now_ms`.
    #[must_use]
    pub fn is_expired(&self, now_ms: u64) -> bool {
        if self.expiration < now_ms / 1000 {
            return true;
        }
        self.status == Status::InProgress
            && self
                .in_progress_expiration
                .is_some_and(|deadline| deadline < now_ms)
    }
}
