//! Property tests for the trace header parser.

use powertools_tracer::TraceContext;
use proptest::prelude::*;

proptest! {
    /// Any well-formed header parses back to its parts, whatever the order of its fields.
    #[test]
    fn well_formed_headers_round_trip(
        epoch in "[0-9a-f]{8}",
        random in "[0-9a-f]{24}",
        parent in "[0-9a-f]{16}",
        sampled in any::<bool>(),
        reversed in any::<bool>(),
    ) {
        let root = format!("Root=1-{epoch}-{random}");
        let parent_part = format!("Parent={parent}");
        let sampled_part = format!("Sampled={}", u8::from(sampled));
        let mut parts = [root, parent_part, sampled_part];
        if reversed {
            parts.reverse();
        }
        let ctx = TraceContext::parse(&parts.join(";"));
        prop_assert_eq!(ctx, Some(TraceContext {
            trace_id: format!("1-{epoch}-{random}"),
            parent_id: parent,
            sampled,
        }));
    }

    /// The parser never panics on arbitrary input.
    #[test]
    fn arbitrary_text_never_panics(text in ".*") {
        let _ = TraceContext::parse(&text);
    }
}
