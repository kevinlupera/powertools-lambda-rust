//! The X-Ray trace header Lambda passes to each invocation.

/// Where a subsegment belongs in X-Ray: the trace, the Lambda function segment that is its
/// parent, and whether the trace was sampled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceContext {
    /// `1-<8 hex>-<24 hex>`.
    pub trace_id: String,
    /// Id of the segment Lambda created for this invocation.
    pub parent_id: String,
    /// Only sampled traces are sent.
    pub sampled: bool,
}

impl TraceContext {
    /// Parses `Root=...;Parent=...;Sampled=...`. Returns `None` when `Root` or `Parent` is
    /// missing.
    ///
    /// ```
    /// use powertools_tracer::TraceContext;
    ///
    /// let ctx = TraceContext::parse(
    ///     "Root=1-5759e988-bd862e3fe1be46a994272793;Parent=53995c3f42cd8ad8;Sampled=1",
    /// )
    /// .unwrap();
    /// assert_eq!(ctx.parent_id, "53995c3f42cd8ad8");
    /// assert!(ctx.sampled);
    /// ```
    #[must_use]
    pub fn parse(header: &str) -> Option<Self> {
        let mut trace_id = None;
        let mut parent_id = None;
        let mut sampled = false;
        for part in header.split(';') {
            let Some((key, value)) = part.trim().split_once('=') else {
                continue;
            };
            match key {
                "Root" => trace_id = Some(value.to_string()),
                "Parent" => parent_id = Some(value.to_string()),
                "Sampled" => sampled = value == "1",
                _ => {}
            }
        }
        Some(Self {
            trace_id: trace_id.filter(|v| !v.is_empty())?,
            parent_id: parent_id.filter(|v| !v.is_empty())?,
            sampled,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsampled_and_incomplete_headers() {
        let ctx = TraceContext::parse("Root=1-a-b;Parent=c;Sampled=0");
        assert_eq!(ctx.map(|c| c.sampled), Some(false));
        assert_eq!(TraceContext::parse("Root=1-a-b"), None);
        assert_eq!(TraceContext::parse(""), None);
    }
}
