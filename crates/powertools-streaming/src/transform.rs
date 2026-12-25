//! Transformations that read a stream as gzip, lines, CSV or zip, without loading it into
//! memory. They work on any `tokio` reader, including [`crate::SeekableStream`] and `S3Object`.

use async_compression::tokio::bufread::GzipDecoder;
use futures_util::Stream;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncSeek, BufReader, Lines};

use crate::zip::ZipArchive;

/// Transformations for any `tokio` reader.
pub trait ReadTransforms: AsyncRead + Unpin + Send + Sized {
    /// Decompresses gzip, including files made of several gzip members (as `cat a.gz b.gz`).
    fn gunzip(self) -> GzipDecoder<BufReader<Self>> {
        let mut decoder = GzipDecoder::new(BufReader::new(self));
        decoder.multiple_members(true);
        decoder
    }

    /// Reads text lines, without the line ending.
    fn read_lines(self) -> Lines<BufReader<Self>> {
        BufReader::new(self).lines()
    }

    /// Reads CSV with a header row, each row as a `T`: a struct with `#[derive(Deserialize)]`,
    /// or a `HashMap<String, String>` like Python's `csv.DictReader`.
    fn csv<'r, T: DeserializeOwned + 'r>(
        self,
    ) -> impl Stream<Item = Result<T, csv_async::Error>> + Send + Unpin + 'r
    where
        Self: 'r,
    {
        self.csv_with(csv_async::AsyncReaderBuilder::new())
    }

    /// Like [`ReadTransforms::csv`] with your own options: delimiter, quoting, no header row.
    fn csv_with<'r, T: DeserializeOwned + 'r>(
        self,
        options: csv_async::AsyncReaderBuilder,
    ) -> impl Stream<Item = Result<T, csv_async::Error>> + Send + Unpin + 'r
    where
        Self: 'r,
    {
        Box::pin(options.create_deserializer(self).into_deserialize::<T>())
    }
}

impl<R: AsyncRead + Unpin + Send> ReadTransforms for R {}

/// Opens a seekable reader as a zip file. Only the central directory and the entries you read
/// are fetched, so a single file can be taken out of a large archive in S3.
///
/// # Errors
///
/// [`crate::StreamingError::Zip`] when the data is not a zip file.
pub async fn zip<R>(reader: R) -> Result<ZipArchive<BufReader<R>>, crate::StreamingError>
where
    R: AsyncRead + AsyncSeek + Unpin + Send,
{
    ZipArchive::open(BufReader::new(reader)).await
}
