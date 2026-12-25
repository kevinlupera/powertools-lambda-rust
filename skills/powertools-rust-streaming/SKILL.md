---
name: powertools-rust-streaming
description: Reads large S3 objects in an AWS Lambda function written in Rust with the powertools-lambda crate, row by row or line by line without loading them into memory, including gzip, CSV and zip files. Use when the user asks to process big files from S3, avoid out-of-memory errors in a Lambda, read CSV, gzip, log or zip files from S3, react to S3 upload events, or match Powertools streaming from Python.
---

# Streaming large S3 files in a Rust Lambda

## 1. Dependencies

```toml
powertools-lambda = { version = "0.1", features = ["logger", "streaming-s3"] }
aws-config = "1"
aws-sdk-s3 = "1"
futures-util = "0.3"
```

Create one `aws_sdk_s3::Client` in `main` and clone it into the handler.

## 2. Pick the reader

| File | Code |
| --- | --- |
| CSV into a struct | `S3Object::open(&s3, b, k).await?.csv::<Row>()` |
| CSV, any columns | `.csv::<HashMap<String, String>>()` |
| Gzip CSV | `.gunzip().csv::<Row>()` |
| Other delimiter, no header | `.csv_with(builder)` with `csv_async::AsyncReaderBuilder` |
| Text or JSON lines | `.read_lines()` then `next_line().await?`; `.gunzip().read_lines()` for `.gz` |
| One file in a zip | `transform::zip(object).await?` then `entry_by_name(name).await?` |
| Bytes at an offset | `object.seek(SeekFrom::Start(n)).await?` then read |

Read with `while let Some(row) = rows.try_next().await? { ... }` and keep only aggregates or
small batches. Collecting every row into a `Vec` loses the point.

## 3. S3 events

Keys in S3 notifications are URL-encoded with `+` for spaces: decode them before opening
(`examples/sales-report` has `decode_key`). Check the extension case-insensitively.

## 4. Things to know

- Ranged reads are pinned to the `ETag` from open, or to `version_id` when given, so a file
  overwritten mid-read fails rather than mixing versions.
- Every seek to a new position is a new `GetObject`; read forward when you can.
- Zip entries must be stored or deflate.
- The role needs `s3:GetObject` (HeadObject uses the same permission).

## 5. Test

Implement `RangeSource` over a `Vec<u8>` and wrap it in `SeekableStream`: it behaves like an
S3 object and lets you count requests. For the transformations, any `&[u8]` is a reader.
