use async_zip::tokio::read::seek::ZipFileReader;
use tokio::io::{AsyncBufRead, AsyncRead, AsyncSeek};
use tokio_util::compat::FuturesAsyncReadCompatExt as _;

use crate::error::StreamingError;

fn zip_error(error: impl std::fmt::Display) -> StreamingError {
    StreamingError::Zip(error.to_string())
}

/// One file in a zip archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipEntry {
    /// Its position in the archive.
    pub index: usize,
    /// Its path inside the archive.
    pub name: String,
    /// Size once extracted.
    pub size: u64,
    /// Size inside the archive.
    pub compressed_size: u64,
    /// Whether it is a directory.
    pub is_dir: bool,
}

/// A zip archive read from a seekable stream, like Python's `ZipFile` over a Powertools
/// `S3Object`. Supports stored and deflate entries.
pub struct ZipArchive<R: AsyncBufRead + AsyncSeek + Unpin> {
    reader: ZipFileReader<R>,
}

impl<R: AsyncBufRead + AsyncSeek + Unpin> std::fmt::Debug for ZipArchive<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZipArchive")
            .field("entries", &self.entries().len())
            .finish()
    }
}

impl<R: AsyncBufRead + AsyncSeek + Unpin> ZipArchive<R> {
    pub(crate) async fn open(reader: R) -> Result<Self, StreamingError> {
        let reader = ZipFileReader::with_tokio(reader).await.map_err(zip_error)?;
        Ok(Self { reader })
    }

    /// The files in the archive.
    #[must_use]
    pub fn entries(&self) -> Vec<ZipEntry> {
        self.reader
            .file()
            .entries()
            .iter()
            .enumerate()
            .map(|(index, entry)| ZipEntry {
                index,
                name: entry.filename().as_str().unwrap_or_default().to_string(),
                size: entry.uncompressed_size(),
                compressed_size: entry.compressed_size(),
                is_dir: entry.dir().unwrap_or(false),
            })
            .collect()
    }

    /// The index of the entry named `name`.
    #[must_use]
    pub fn find(&self, name: &str) -> Option<usize> {
        self.entries()
            .into_iter()
            .find(|entry| entry.name == name)
            .map(|entry| entry.index)
    }

    /// Reads entry `index`, decompressed, as a `tokio` reader. Only that entry's bytes are
    /// fetched.
    ///
    /// # Errors
    ///
    /// [`StreamingError::Zip`] when there is no such entry or its compression is unsupported.
    pub async fn entry(
        &mut self,
        index: usize,
    ) -> Result<impl AsyncRead + Unpin + Send + '_, StreamingError>
    where
        R: Send,
    {
        let reader = self
            .reader
            .reader_without_entry(index)
            .await
            .map_err(zip_error)?;
        Ok(reader.compat())
    }

    /// Reads the entry named `name`, like [`ZipArchive::entry`].
    ///
    /// # Errors
    ///
    /// [`StreamingError::Zip`] when there is no entry with that name.
    pub async fn entry_by_name(
        &mut self,
        name: &str,
    ) -> Result<impl AsyncRead + Unpin + Send + '_, StreamingError>
    where
        R: Send,
    {
        let index = self
            .find(name)
            .ok_or_else(|| StreamingError::Zip(format!("no entry named {name}")))?;
        self.entry(index).await
    }
}
