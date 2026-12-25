//! Behavior of the seekable stream and the transformations, with an in-memory source that
//! counts its range requests like S3 would receive them.

use std::collections::HashMap;
use std::io::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures_util::TryStreamExt;
use powertools_streaming::{
    Body, OpenFuture, RangeSource, ReadTransforms, SeekableStream, transform,
};
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncSeekExt, SeekFrom};

#[derive(Clone)]
struct MemorySource {
    data: Arc<Vec<u8>>,
    opens: Arc<AtomicUsize>,
}

impl RangeSource for MemorySource {
    fn open(&self, start: u64) -> OpenFuture {
        self.opens.fetch_add(1, Ordering::SeqCst);
        let start = usize::try_from(start)
            .unwrap_or(usize::MAX)
            .min(self.data.len());
        let rest = self.data[start..].to_vec();
        Box::pin(async move {
            let body: Body = Box::pin(std::io::Cursor::new(rest));
            Ok(body)
        })
    }
}

fn stream(data: Vec<u8>) -> (SeekableStream, Arc<AtomicUsize>) {
    let opens = Arc::new(AtomicUsize::new(0));
    let size = data.len() as u64;
    let source = MemorySource {
        data: Arc::new(data),
        opens: Arc::clone(&opens),
    };
    (SeekableStream::new(source, size), opens)
}

fn gzip(text: &str) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    let Ok(()) = encoder.write_all(text.as_bytes()) else {
        unreachable!()
    };
    let Ok(bytes) = encoder.finish() else {
        unreachable!()
    };
    bytes
}

#[tokio::test]
async fn reads_everything_with_one_request() {
    let data: Vec<u8> = (0..=255).cycle().take(100_000).collect();
    let (mut reader, opens) = stream(data.clone());
    let mut read = Vec::new();
    reader.read_to_end(&mut read).await.unwrap();
    assert_eq!(read, data);
    assert_eq!(opens.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn seeking_opens_a_new_request_only_when_the_position_changes() {
    let (mut reader, opens) = stream(b"0123456789".to_vec());
    let mut two = [0; 2];
    reader.read_exact(&mut two).await.unwrap();
    assert_eq!(&two, b"01");
    reader.seek(SeekFrom::Current(0)).await.unwrap();
    reader.read_exact(&mut two).await.unwrap();
    assert_eq!(&two, b"23");
    assert_eq!(
        opens.load(Ordering::SeqCst),
        1,
        "same position keeps the request"
    );

    reader.seek(SeekFrom::End(-3)).await.unwrap();
    let mut rest = String::new();
    reader.read_to_string(&mut rest).await.unwrap();
    assert_eq!(rest, "789");
    assert_eq!(opens.load(Ordering::SeqCst), 2);

    reader.seek(SeekFrom::Start(50)).await.unwrap();
    let mut nothing = Vec::new();
    assert_eq!(reader.read_to_end(&mut nothing).await.unwrap(), 0);
    assert_eq!(
        opens.load(Ordering::SeqCst),
        2,
        "past the end needs no request"
    );
    assert!(reader.seek(SeekFrom::Current(-100)).await.is_err());
}

#[derive(Debug, Deserialize, PartialEq)]
struct Sale {
    sku: String,
    amount: f64,
}

#[tokio::test]
async fn reads_gzip_csv_rows_into_types_and_maps() {
    let csv = "sku,amount\nMUG,12.5\n\"TEA, green\",8\n";
    let (reader, _) = stream(gzip(csv));
    let sales: Vec<Sale> = reader.gunzip().csv().try_collect().await.unwrap();
    assert_eq!(
        sales,
        [
            Sale {
                sku: "MUG".into(),
                amount: 12.5
            },
            Sale {
                sku: "TEA, green".into(),
                amount: 8.0
            },
        ]
    );

    let (reader, _) = stream(csv.as_bytes().to_vec());
    let rows: Vec<HashMap<String, String>> = reader.csv().try_collect().await.unwrap();
    assert_eq!(rows[1]["sku"], "TEA, green");

    let mut options = csv_async::AsyncReaderBuilder::new();
    options.delimiter(b';');
    let (reader, _) = stream(b"sku;amount\nMUG;1\n".to_vec());
    let sales: Vec<Sale> = reader.csv_with(options).try_collect().await.unwrap();
    assert_eq!(sales[0].sku, "MUG");
}

#[tokio::test]
async fn reads_lines_across_gzip_members() {
    let mut data = gzip("first\nsecond\n");
    data.extend(gzip("third\n"));
    let (reader, _) = stream(data);
    let mut lines = reader.gunzip().read_lines();
    let mut seen = Vec::new();
    while let Some(line) = lines.next_line().await.unwrap() {
        seen.push(line);
    }
    assert_eq!(seen, ["first", "second", "third"]);
}

#[tokio::test]
async fn reads_one_entry_of_a_zip_without_the_rest() {
    let bytes = include_bytes!("fixtures/reports.zip").to_vec();
    let (reader, opens) = stream(bytes);
    let mut archive = transform::zip(reader).await.unwrap();
    let names: Vec<String> = archive.entries().into_iter().map(|e| e.name).collect();
    assert_eq!(names, ["reports/sales.csv", "README.txt"]);

    let mut readme = String::new();
    archive
        .entry_by_name("README.txt")
        .await
        .unwrap()
        .read_to_string(&mut readme)
        .await
        .unwrap();
    assert_eq!(readme, "monthly reports\n");

    let mut csv = String::new();
    archive
        .entry(0)
        .await
        .unwrap()
        .read_to_string(&mut csv)
        .await
        .unwrap();
    assert_eq!(csv.lines().count(), 600);
    assert!(
        opens.load(Ordering::SeqCst) >= 2,
        "the directory and the entries are separate reads"
    );
    assert!(archive.entry_by_name("missing.txt").await.is_err());
}

#[tokio::test]
async fn reports_a_source_that_ends_early() {
    struct Short;
    impl RangeSource for Short {
        fn open(&self, _start: u64) -> OpenFuture {
            Box::pin(async {
                let body: Body = Box::pin(std::io::Cursor::new(b"abc".to_vec()));
                Ok(body)
            })
        }
    }
    let mut reader = SeekableStream::new(Short, 10);
    let mut all = Vec::new();
    let error = reader.read_to_end(&mut all).await.unwrap_err();
    insta::assert_snapshot!(error.to_string(), @"the source ended at byte 3 of 10");
}
