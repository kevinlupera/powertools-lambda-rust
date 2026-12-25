//! Streaming for AWS Lambda functions written in Rust, like Powertools for AWS Lambda
//! (Python): read S3 objects larger than the function's memory, a few bytes at a time.
//!
//! - `S3Object` (feature `s3`) is a `tokio` reader that fetches only what you read, with
//!   `Range` requests, and can seek, so a zip's central directory or one line near the end
//!   costs a small request instead of the whole object.
//! - [`ReadTransforms`] decompress gzip, split lines and parse CSV rows into your types, on
//!   S3 objects or any other reader.
//! - [`transform::zip`] opens a zip archive in place and reads single entries.
//! - [`SeekableStream`] and [`RangeSource`] give any ranged source the same behavior.
//!
//! ```
//! # tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async {
//! use futures_util::TryStreamExt;
//! use powertools_streaming::ReadTransforms;
//! use serde::Deserialize;
//!
//! #[derive(Deserialize)]
//! struct Sale { sku: String, amount: f64 }
//!
//! let csv: &'static [u8] = b"sku,amount\nMUG,12.5\nTEA,8\n";
//! let total: f64 = csv.csv::<Sale>().map_ok(|sale| sale.amount).try_collect::<Vec<_>>().await.unwrap().iter().sum();
//! assert_eq!(total, 20.5);
//! # });
//! ```
#![cfg_attr(docsrs, feature(doc_cfg))]

mod error;
#[cfg(feature = "s3")]
mod s3;
mod seekable;
pub mod transform;
mod zip;

pub use error::StreamingError;
#[cfg(feature = "s3")]
pub use s3::{S3Object, S3ObjectBuilder};
pub use seekable::{Body, OpenFuture, RangeSource, SeekableStream};
pub use transform::ReadTransforms;
pub use zip::{ZipArchive, ZipEntry};

/// The `csv-async` crate, for [`ReadTransforms::csv_with`] options and errors.
pub use csv_async;
