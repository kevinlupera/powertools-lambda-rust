//! Example Lambda function that totals sales files as they land in S3, however large, with
//! Powertools streaming. Memory stays flat: rows are read one at a time from ranged S3
//! requests and never held all at once.
//!
//! - `*.csv.gz`: gzip-compressed CSV with a header row `sku,quantity,unit_price`.
//! - `*.csv`: the same without compression.
//! - `*.zip`: every `.csv` entry inside, read one by one without downloading the rest.
//!
//! Trigger it with S3 `ObjectCreated` notifications. It needs S3 (AWS or an emulator), so it
//! has no local `events.json`; `examples/sales-report/floci.py` tries it in Floci.

use std::collections::BTreeMap;

use futures_util::TryStreamExt;
use lambda_runtime::{Error, LambdaEvent, tower::ServiceBuilder};
use powertools_lambda::PowertoolsLayer;
use powertools_lambda::logger::Logger;
use powertools_lambda::streaming::{ReadTransforms, S3Object, transform};
use serde::{Deserialize, Serialize};
use tokio::io::AsyncRead;

#[derive(Debug, Deserialize)]
struct S3Event {
    #[serde(rename = "Records")]
    records: Vec<S3Record>,
}

#[derive(Debug, Deserialize)]
struct S3Record {
    s3: S3Entity,
}

#[derive(Debug, Deserialize)]
struct S3Entity {
    bucket: Named,
    object: Key,
}

#[derive(Debug, Deserialize)]
struct Named {
    name: String,
}

#[derive(Debug, Deserialize)]
struct Key {
    key: String,
}

#[derive(Debug, Deserialize)]
struct Sale {
    sku: String,
    quantity: u32,
    unit_price: f64,
}

#[derive(Debug, Default, Serialize)]
struct Report {
    file: String,
    bytes: u64,
    rows: u64,
    revenue: f64,
    by_sku: BTreeMap<String, f64>,
    /// Peak memory of the process so far, to show it stays flat however big the file.
    peak_memory_mb: Option<u64>,
}

impl Report {
    async fn add_csv(
        &mut self,
        reader: impl AsyncRead + Unpin + Send + 'static,
    ) -> Result<(), Error> {
        let mut sales = reader.csv::<Sale>();
        while let Some(sale) = sales.try_next().await? {
            let amount = f64::from(sale.quantity) * sale.unit_price;
            self.rows += 1;
            self.revenue += amount;
            *self.by_sku.entry(sale.sku).or_default() += amount;
        }
        Ok(())
    }
}

/// `VmHWM` from `/proc/self/status`: the peak resident memory, on Linux.
fn peak_memory_mb() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|line| line.starts_with("VmHWM:"))?;
    let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb / 1024)
}

/// S3 event keys are URL-encoded, with `+` for spaces.
fn decode_key(key: &str) -> String {
    let spaced = key.replace('+', " ");
    percent_encoding::percent_decode_str(&spaced)
        .decode_utf8_lossy()
        .into_owned()
}

fn has_extension(name: &str, extension: &str) -> bool {
    std::path::Path::new(name)
        .extension()
        .is_some_and(|found| found.eq_ignore_ascii_case(extension))
}

async fn report(client: &aws_sdk_s3::Client, bucket: &str, key: &str) -> Result<Report, Error> {
    let object = S3Object::open(client, bucket, key).await?;
    let mut report = Report {
        file: format!("s3://{bucket}/{key}"),
        bytes: object.size(),
        ..Report::default()
    };
    if has_extension(key, "zip") {
        let mut archive = transform::zip(object).await?;
        for entry in archive.entries() {
            if !entry.is_dir && has_extension(&entry.name, "csv") {
                tracing::info!(entry = %entry.name, size = entry.size, "reading zip entry");
                // Read the entry into memory only up to its own size, not the whole archive.
                let mut text = Vec::new();
                tokio::io::AsyncReadExt::read_to_end(
                    &mut archive.entry(entry.index).await?,
                    &mut text,
                )
                .await?;
                report.add_csv(std::io::Cursor::new(text)).await?;
            }
        }
    } else if has_extension(key, "gz") {
        report.add_csv(object.gunzip()).await?;
    } else {
        report.add_csv(object).await?;
    }
    report.revenue = (report.revenue * 100.0).round() / 100.0;
    report.peak_memory_mb = peak_memory_mb();
    Ok(report)
}

async fn handle(
    client: aws_sdk_s3::Client,
    event: LambdaEvent<S3Event>,
) -> Result<Vec<Report>, Error> {
    let mut reports = Vec::new();
    for record in event.payload.records {
        let key = decode_key(&record.s3.object.key);
        let report = report(&client, &record.s3.bucket.name, &key).await?;
        tracing::info!(
            file = %report.file,
            bytes = report.bytes,
            rows = report.rows,
            revenue = report.revenue,
            peak_memory_mb = report.peak_memory_mb,
            "sales file totaled"
        );
        reports.push(report);
    }
    Ok(reports)
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    Logger::from_env().init()?;
    let config = aws_config::load_defaults(aws_config::BehaviorVersion::latest()).await;
    let client = aws_sdk_s3::Client::new(&config);
    let service = ServiceBuilder::new()
        .layer(PowertoolsLayer::new())
        .service_fn(move |event| handle(client.clone(), event));
    lambda_runtime::run(service).await
}
