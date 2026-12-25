//! A seekable stream over any source that can start reading at a byte offset, such as an S3
//! object read with HTTP `Range` requests.

use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, ready};

use tokio::io::{AsyncBufRead, AsyncRead, AsyncSeek, ReadBuf, SeekFrom};

/// A body that reads from some offset to the end.
pub type Body = Pin<Box<dyn AsyncBufRead + Send>>;

/// A pending request for a [`Body`].
pub type OpenFuture = Pin<Box<dyn Future<Output = io::Result<Body>> + Send>>;

/// Something that can be read from any byte offset, like an S3 object with `Range` requests.
pub trait RangeSource: Send + Sync + 'static {
    /// Starts reading at `start`, to the end of the data.
    fn open(&self, start: u64) -> OpenFuture;
}

enum State {
    Idle,
    Opening(OpenFuture),
    Reading(Body),
}

/// Reads a [`RangeSource`] as a `tokio` [`AsyncRead`] and [`AsyncSeek`] stream, like
/// Powertools' seekable S3 stream: it opens one request at the current position and keeps
/// reading from it; a seek to another position drops that request and the next read opens a
/// new one there. Reading past the end returns end of file without a request.
pub struct SeekableStream {
    source: Arc<dyn RangeSource>,
    size: u64,
    position: u64,
    state: State,
}

impl std::fmt::Debug for SeekableStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SeekableStream")
            .field("size", &self.size)
            .field("position", &self.position)
            .finish_non_exhaustive()
    }
}

impl SeekableStream {
    /// A stream over `source`, which holds `size` bytes.
    pub fn new(source: impl RangeSource, size: u64) -> Self {
        Self {
            source: Arc::new(source),
            size,
            position: 0,
            state: State::Idle,
        }
    }

    /// Total size in bytes.
    #[must_use]
    pub fn size(&self) -> u64 {
        self.size
    }

    /// Current position.
    #[must_use]
    pub fn position(&self) -> u64 {
        self.position
    }
}

impl AsyncRead for SeekableStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if buf.remaining() == 0 {
            return Poll::Ready(Ok(()));
        }
        loop {
            if this.position >= this.size {
                this.state = State::Idle;
                return Poll::Ready(Ok(()));
            }
            match &mut this.state {
                State::Idle => this.state = State::Opening(this.source.open(this.position)),
                State::Opening(open) => match ready!(open.as_mut().poll(cx)) {
                    Ok(body) => this.state = State::Reading(body),
                    Err(error) => {
                        this.state = State::Idle;
                        return Poll::Ready(Err(error));
                    }
                },
                State::Reading(body) => {
                    let before = buf.filled().len();
                    if let Err(error) = ready!(body.as_mut().poll_read(cx, buf)) {
                        this.state = State::Idle;
                        return Poll::Ready(Err(error));
                    }
                    let read = buf.filled().len() - before;
                    if read == 0 {
                        // The response ended before the object did: report it instead of
                        // looping on new requests.
                        this.state = State::Idle;
                        return Poll::Ready(Err(io::Error::new(
                            io::ErrorKind::UnexpectedEof,
                            format!(
                                "the source ended at byte {} of {}",
                                this.position, this.size
                            ),
                        )));
                    }
                    this.position += read as u64;
                    return Poll::Ready(Ok(()));
                }
            }
        }
    }
}

impl AsyncSeek for SeekableStream {
    fn start_seek(self: Pin<&mut Self>, position: SeekFrom) -> io::Result<()> {
        let this = self.get_mut();
        let target = match position {
            SeekFrom::Start(offset) => Some(offset),
            SeekFrom::End(offset) => this.size.checked_add_signed(offset),
            SeekFrom::Current(offset) => this.position.checked_add_signed(offset),
        };
        let Some(target) = target else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "seek to a negative or overflowing position",
            ));
        };
        if target != this.position {
            this.state = State::Idle;
            this.position = target;
        }
        Ok(())
    }

    fn poll_complete(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<u64>> {
        Poll::Ready(Ok(self.position))
    }
}
