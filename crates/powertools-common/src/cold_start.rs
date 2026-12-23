use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Tracks whether the next invocation is a cold start.
///
/// The first call to [`ColdStart::take`] returns `true` and every later call returns `false`.
/// Clones share the same state, so a single tracker can be handed to several layers.
///
/// ```
/// use powertools_common::ColdStart;
///
/// let cold_start = ColdStart::new();
/// assert!(cold_start.take());
/// assert!(!cold_start.take());
/// ```
#[derive(Debug, Clone)]
pub struct ColdStart {
    first: Arc<AtomicBool>,
}

impl ColdStart {
    /// Creates a tracker whose next [`take`](Self::take) reports a cold start.
    #[must_use]
    pub fn new() -> Self {
        Self {
            first: Arc::new(AtomicBool::new(true)),
        }
    }

    /// Returns `true` the first time it is called on this tracker, `false` afterwards.
    #[must_use]
    pub fn take(&self) -> bool {
        self.first.swap(false, Ordering::AcqRel)
    }
}

impl Default for ColdStart {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clones_share_state() {
        let a = ColdStart::new();
        let b = a.clone();
        assert!(b.take());
        assert!(!a.take());
    }
}
