//! Helpers for the X-Ray trace header.

/// Extracts the `Root` trace id from an X-Ray trace header.
///
/// Lambda passes the header as `Root=1-...;Parent=...;Sampled=1`. Powertools logs only the
/// root id, so this returns `1-...`. A value without `Root=` is returned as it is.
///
/// ```
/// use powertools_common::xray::root_trace_id;
///
/// let header = "Root=1-5759e988-bd862e3fe1be46a994272793;Parent=53995c3f42cd8ad8;Sampled=1";
/// assert_eq!(root_trace_id(header), "1-5759e988-bd862e3fe1be46a994272793");
/// ```
#[must_use]
pub fn root_trace_id(header: &str) -> &str {
    header
        .split(';')
        .find_map(|part| part.trim().strip_prefix("Root="))
        .unwrap_or(header)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_id_is_returned_unchanged() {
        assert_eq!(root_trace_id("1-abc-def"), "1-abc-def");
    }

    #[test]
    fn root_can_be_in_any_position() {
        assert_eq!(root_trace_id("Sampled=0; Root=1-abc-def"), "1-abc-def");
    }
}

#[cfg(test)]
mod properties {
    use proptest::prelude::*;

    use super::root_trace_id;

    proptest! {
        #[test]
        fn result_is_always_part_of_the_input(header in any::<String>()) {
            let root = root_trace_id(&header);
            prop_assert!(header.contains(root));
        }

        #[test]
        fn root_is_found_wherever_it_is(
            root in "1-[0-9a-f]{8}-[0-9a-f]{24}",
            parent in "[0-9a-f]{16}",
            root_first in any::<bool>(),
        ) {
            let header = if root_first {
                format!("Root={root};Parent={parent};Sampled=1")
            } else {
                format!("Parent={parent};Root={root};Sampled=1")
            };
            prop_assert_eq!(root_trace_id(&header), root.as_str());
        }
    }
}
