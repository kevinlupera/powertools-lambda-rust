//! Any sequence of seeks and reads returns the same bytes as slicing the data.

use std::sync::Arc;

use powertools_streaming::{Body, OpenFuture, RangeSource, SeekableStream};
use proptest::prelude::*;
use tokio::io::{AsyncReadExt, AsyncSeekExt, SeekFrom};

struct MemorySource(Arc<Vec<u8>>);

impl RangeSource for MemorySource {
    fn open(&self, start: u64) -> OpenFuture {
        let start = usize::try_from(start)
            .unwrap_or(usize::MAX)
            .min(self.0.len());
        let rest = self.0[start..].to_vec();
        Box::pin(async move {
            let body: Body = Box::pin(std::io::Cursor::new(rest));
            Ok(body)
        })
    }
}

proptest! {
    #[test]
    fn seeks_and_reads_match_slices(
        data in proptest::collection::vec(any::<u8>(), 0..2000),
        steps in proptest::collection::vec((0usize..2100, 0usize..300), 1..12),
    ) {
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        runtime.block_on(async {
            let data = Arc::new(data);
            let mut reader = SeekableStream::new(MemorySource(Arc::clone(&data)), data.len() as u64);
            for (at, length) in steps {
                reader.seek(SeekFrom::Start(at as u64)).await.unwrap();
                let mut buf = vec![0; length];
                let mut filled = 0;
                while filled < length {
                    let n = reader.read(&mut buf[filled..]).await.unwrap();
                    if n == 0 { break; }
                    filled += n;
                }
                let start = at.min(data.len());
                let end = (at + length).min(data.len());
                prop_assert_eq!(&buf[..filled], &data[start..end]);
            }
            Ok(())
        })?;
    }
}
