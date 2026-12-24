//! The response lists exactly the records whose handler failed.

use powertools_batch::{BatchProcessor, SqsRecord};
use proptest::prelude::*;

proptest! {
    #[test]
    fn failures_match_the_failed_records(pattern in prop::collection::vec(any::<bool>(), 1..40), concurrency in 1_usize..8) {
        let records: Vec<SqsRecord> = pattern
            .iter()
            .enumerate()
            .map(|(i, fail)| SqsRecord {
                message_id: Some(format!("m{i}")),
                body: Some(fail.to_string()),
                ..SqsRecord::default()
            })
            .collect();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        let result = runtime.block_on(
            BatchProcessor::new()
                .with_concurrency(concurrency)
                .raise_on_entire_batch_failure(false)
                .process(records, |record| async move {
                    if record.body.as_deref() == Some("true") { Err("boom") } else { Ok(()) }
                }),
        );
        let ids: Vec<String> = result.unwrap().batch_item_failures.into_iter().map(|f| f.item_identifier).collect();
        let expected: Vec<String> = pattern.iter().enumerate().filter(|(_, f)| **f).map(|(i, _)| format!("m{i}")).collect();
        prop_assert_eq!(ids, expected);
    }
}
