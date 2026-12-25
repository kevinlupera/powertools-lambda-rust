//! Reading S3 objects with ranged `GetObject` requests.

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use aws_sdk_s3::Client;
use tokio::io::{AsyncRead, AsyncSeek, ReadBuf, SeekFrom};

use crate::error::StreamingError;
use crate::seekable::{Body, OpenFuture, RangeSource, SeekableStream};

#[derive(Clone)]
struct S3Source {
    client: Client,
    bucket: String,
    key: String,
    version_id: Option<String>,
    etag: Option<String>,
}

impl RangeSource for S3Source {
    fn open(&self, start: u64) -> OpenFuture {
        let source = self.clone();
        Box::pin(async move {
            tracing::debug!(bucket = %source.bucket, key = %source.key, start, "opening S3 stream");
            let mut request = source
                .client
                .get_object()
                .bucket(&source.bucket)
                .key(&source.key)
                .range(format!("bytes={start}-"));
            request = match (&source.version_id, &source.etag) {
                (Some(version), _) => request.version_id(version),
                // Without a version, refuse to mix bytes of an object that changed mid-read.
                (None, Some(etag)) => request.if_match(etag),
                (None, None) => request,
            };
            let output = request.send().await.map_err(|error| {
                io::Error::other(StreamingError::S3(format!(
                    "{}",
                    aws_sdk_s3::error::DisplayErrorContext(&error)
                )))
            })?;
            let body: Body = Box::pin(output.body.into_async_read());
            Ok(body)
        })
    }
}

/// An S3 object read as a stream, like Powertools' `S3Object`: it implements `tokio`'s
/// [`AsyncRead`] and [`AsyncSeek`], fetching only the bytes you read with HTTP `Range`
/// requests. Use the [`crate::ReadTransforms`] on it for gzip, lines and CSV, or
/// [`crate::transform::zip`] to open a zip archive in place.
///
/// ```no_run
/// # async fn run(client: aws_sdk_s3::Client) -> Result<(), Box<dyn std::error::Error>> {
/// use futures_util::TryStreamExt;
/// use powertools_streaming::{ReadTransforms, S3Object};
///
/// let object = S3Object::open(&client, "bucket", "orders/2026-12-24.csv.gz").await?;
/// let mut rows = object.gunzip().csv::<std::collections::HashMap<String, String>>();
/// while let Some(row) = rows.try_next().await? {
///     println!("{}", row["order_id"]);
/// }
/// # Ok(())
/// # }
/// ```
#[derive(Debug)]
pub struct S3Object {
    bucket: String,
    key: String,
    version_id: Option<String>,
    etag: Option<String>,
    content_type: Option<String>,
    stream: SeekableStream,
}

/// Options for [`S3Object::builder`].
#[derive(Debug)]
pub struct S3ObjectBuilder {
    client: Client,
    bucket: String,
    key: String,
    version_id: Option<String>,
}

impl S3ObjectBuilder {
    /// Reads this version of the object, in a versioned bucket.
    #[must_use]
    pub fn version_id(mut self, version_id: impl Into<String>) -> Self {
        self.version_id = Some(version_id.into());
        self
    }

    /// Reads the object's size and `ETag` with `HeadObject`; the data is only fetched when
    /// read.
    ///
    /// # Errors
    ///
    /// [`StreamingError::S3`] when the object does not exist or cannot be read.
    pub async fn open(self) -> Result<S3Object, StreamingError> {
        let head = self
            .client
            .head_object()
            .bucket(&self.bucket)
            .key(&self.key)
            .set_version_id(self.version_id.clone())
            .send()
            .await
            .map_err(|error| {
                StreamingError::S3(format!(
                    "{}",
                    aws_sdk_s3::error::DisplayErrorContext(&error)
                ))
            })?;
        let size = head
            .content_length()
            .and_then(|length| u64::try_from(length).ok())
            .unwrap_or(0);
        let etag = head.e_tag().map(String::from);
        let source = S3Source {
            client: self.client,
            bucket: self.bucket.clone(),
            key: self.key.clone(),
            version_id: self.version_id.clone(),
            etag: etag.clone(),
        };
        Ok(S3Object {
            bucket: self.bucket,
            key: self.key,
            version_id: self.version_id,
            etag,
            content_type: head.content_type().map(String::from),
            stream: SeekableStream::new(source, size),
        })
    }
}

impl S3Object {
    /// Options before opening, such as a version id.
    pub fn builder(
        client: &Client,
        bucket: impl Into<String>,
        key: impl Into<String>,
    ) -> S3ObjectBuilder {
        S3ObjectBuilder {
            client: client.clone(),
            bucket: bucket.into(),
            key: key.into(),
            version_id: None,
        }
    }

    /// Opens `bucket`/`key` with an S3 client configured from the environment. Create the
    /// client once and use [`S3Object::open`] when you open many objects.
    ///
    /// # Errors
    ///
    /// As [`S3ObjectBuilder::open`].
    pub async fn from_env(
        bucket: impl Into<String>,
        key: impl Into<String>,
    ) -> Result<Self, StreamingError> {
        let config = aws_config::load_defaults(aws_config::BehaviorVersion::latest()).await;
        Self::open(&Client::new(&config), bucket, key).await
    }

    /// Opens `bucket`/`key`. See [`S3ObjectBuilder::open`].
    ///
    /// # Errors
    ///
    /// As [`S3ObjectBuilder::open`].
    pub async fn open(
        client: &Client,
        bucket: impl Into<String>,
        key: impl Into<String>,
    ) -> Result<Self, StreamingError> {
        Self::builder(client, bucket, key).open().await
    }

    /// Size in bytes.
    #[must_use]
    pub fn size(&self) -> u64 {
        self.stream.size()
    }

    /// The bucket.
    #[must_use]
    pub fn bucket(&self) -> &str {
        &self.bucket
    }

    /// The key.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The version read, when one was given.
    #[must_use]
    pub fn version_id(&self) -> Option<&str> {
        self.version_id.as_deref()
    }

    /// The `ETag`, which ranged reads must match.
    #[must_use]
    pub fn etag(&self) -> Option<&str> {
        self.etag.as_deref()
    }

    /// The `Content-Type`.
    #[must_use]
    pub fn content_type(&self) -> Option<&str> {
        self.content_type.as_deref()
    }

    /// The current read position.
    #[must_use]
    pub fn position(&self) -> u64 {
        self.stream.position()
    }
}

impl AsyncRead for S3Object {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().stream).poll_read(cx, buf)
    }
}

impl AsyncSeek for S3Object {
    fn start_seek(self: Pin<&mut Self>, position: SeekFrom) -> io::Result<()> {
        Pin::new(&mut self.get_mut().stream).start_seek(position)
    }

    fn poll_complete(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<u64>> {
        Pin::new(&mut self.get_mut().stream).poll_complete(cx)
    }
}
