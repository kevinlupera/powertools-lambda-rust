//! Checks the EMF documents the metrics utility writes, against Powertools' behavior.

mod support;

use std::sync::Arc;

use lambda_runtime::{Context, LambdaEvent, service_fn};
use powertools_common::PowertoolsLayer;
use powertools_metrics::{Metrics, MetricsError, Resolution, Unit};
use serde_json::Value;
use support::{metrics, metrics_with};
use tower_layer::Layer as _;
use tower_service::Service as _;

#[test]
fn single_metric_matches_powertools_example() {
    let (metrics, buffer) = metrics();
    metrics
        .add_metric("SuccessfulBooking", 1.0, Unit::Count)
        .unwrap();
    metrics.flush().unwrap();
    insta::assert_json_snapshot!(buffer.documents());
}

#[test]
fn values_dimensions_metadata_and_resolution() {
    let (metrics, buffer) = metrics();
    metrics.add_dimension("environment", "prod").unwrap();
    metrics
        .add_metric("TurbineReads", 1.0, Unit::Count)
        .unwrap();
    metrics
        .add_metric("TurbineReads", 8.0, Unit::Count)
        .unwrap();
    metrics
        .add_metric_with_resolution("Latency", 12.5, Unit::Milliseconds, Resolution::High)
        .unwrap();
    metrics.add_metadata("booking_id", "b-123");
    metrics.flush().unwrap();
    insta::assert_json_snapshot!(buffer.documents());
}

#[test]
fn flush_clears_invocation_data_but_keeps_default_dimensions() {
    let (metrics, buffer) = metrics();
    metrics.set_default_dimension("region", "eu").unwrap();
    metrics.add_dimension("environment", "prod").unwrap();
    metrics.add_metadata("booking_id", "b-1");
    metrics.add_metric("A", 1.0, Unit::Count).unwrap();
    metrics.flush().unwrap();
    metrics.add_metric("A", 2.0, Unit::Count).unwrap();
    metrics.flush().unwrap();

    let documents = buffer.documents();
    assert_eq!(documents.len(), 2);
    assert_eq!(
        documents[0]["_aws"]["CloudWatchMetrics"][0]["Dimensions"],
        serde_json::json!([["service", "region", "environment"]])
    );
    assert_eq!(
        documents[1]["_aws"]["CloudWatchMetrics"][0]["Dimensions"],
        serde_json::json!([["service", "region"]])
    );
    assert!(documents[1].get("environment").is_none());
    assert!(documents[1].get("booking_id").is_none());
    assert_eq!(documents[1]["A"], serde_json::json!([2.0]));
}

#[test]
fn nothing_is_written_without_metrics() {
    let (metrics, buffer) = metrics();
    metrics.add_dimension("environment", "prod").unwrap();
    metrics.flush().unwrap();
    assert_eq!(buffer.documents().len(), 0, "no EMF document expected");
}

#[test]
fn the_101st_metric_starts_a_new_document() {
    let (metrics, buffer) = metrics();
    for i in 0..101 {
        metrics
            .add_metric(&format!("Metric{i}"), 1.0, Unit::Count)
            .unwrap();
    }
    metrics.flush().unwrap();
    let documents = buffer.documents();
    assert_eq!(documents.len(), 2);
    let definitions = |d: &Value| {
        d["_aws"]["CloudWatchMetrics"][0]["Metrics"]
            .as_array()
            .map_or(0, Vec::len)
    };
    assert_eq!(definitions(&documents[0]), 100);
    assert_eq!(definitions(&documents[1]), 1);
}

#[test]
fn the_100th_value_of_a_metric_flushes_early() {
    let (metrics, buffer) = metrics();
    for i in 0..101 {
        metrics
            .add_metric("Reads", f64::from(i), Unit::Count)
            .unwrap();
    }
    metrics.flush().unwrap();
    let documents = buffer.documents();
    assert_eq!(documents.len(), 2);
    assert_eq!(documents[0]["Reads"].as_array().map_or(0, Vec::len), 100);
    assert_eq!(documents[1]["Reads"], serde_json::json!([100.0]));
}

#[test]
fn same_metric_with_another_unit_is_an_error() {
    let (metrics, _) = metrics();
    metrics.add_metric("Size", 1.0, Unit::Bytes).unwrap();
    let error = metrics
        .add_metric("Size", 1.0, Unit::Kilobytes)
        .unwrap_err();
    assert!(matches!(error, MetricsError::UnitConflict { .. }));
}

#[test]
fn thirty_dimensions_including_service_is_the_limit() {
    let (metrics, _) = metrics();
    for i in 0..29 {
        metrics.add_dimension(&format!("d{i}"), "v").unwrap();
    }
    let error = metrics.add_dimension("one_too_many", "v").unwrap_err();
    assert!(matches!(
        error,
        MetricsError::TooManyDimensions { count: 31, max: 30 }
    ));
    // Replacing an existing dimension is still fine.
    metrics.add_dimension("d0", "other").unwrap();
}

#[test]
fn invalid_names_are_rejected_and_bad_values_skipped() {
    let (metrics, buffer) = metrics();
    assert!(metrics.add_metric("", 1.0, Unit::Count).is_err());
    assert!(metrics.add_metric("Café", 1.0, Unit::Count).is_err());
    assert!(metrics.add_dimension(":colon", "v").is_err());
    metrics.add_dimension("empty", "").unwrap();
    metrics.add_metric("Nan", f64::NAN, Unit::Count).unwrap();
    metrics.add_metric("Ok", 1.0, Unit::Count).unwrap();
    metrics.flush().unwrap();
    let documents = buffer.documents();
    assert!(documents[0].get("Nan").is_none());
    assert!(documents[0].get("empty").is_none());
    assert_eq!(documents[0]["Ok"], serde_json::json!([1.0]));
}

#[test]
fn namespace_is_required_unless_disabled() {
    assert!(matches!(
        Metrics::from_lookup(|_| None),
        Err(MetricsError::MissingNamespace)
    ));
    let (metrics, buffer) =
        metrics_with(|key| (key == "POWERTOOLS_METRICS_DISABLED").then(|| "true".to_string()));
    assert!(metrics.is_disabled());
    metrics.add_metric("A", 1.0, Unit::Count).unwrap();
    metrics.flush().unwrap();
    assert_eq!(buffer.documents().len(), 0, "no EMF document expected");
}

#[test]
fn single_metric_uses_only_its_own_dimensions() {
    let (metrics, buffer) = metrics();
    metrics.set_default_dimension("region", "eu").unwrap();
    metrics
        .single_metric("Refund", 3.0, Unit::Count, &[("currency", "USD")])
        .unwrap();
    let documents = buffer.documents();
    assert_eq!(
        documents[0]["_aws"]["CloudWatchMetrics"][0]["Dimensions"],
        serde_json::json!([["currency"]])
    );
}

fn context(request_id: &str) -> Context {
    let config = lambda_runtime::Config {
        function_name: "booking-fn".into(),
        memory: 128,
        ..Default::default()
    };
    let mut ctx = Context::default();
    ctx.request_id = request_id.into();
    ctx.env_config = Arc::new(config);
    ctx
}

#[tokio::test]
async fn layer_emits_cold_start_once_and_flushes_every_invocation() {
    let (metrics, buffer) = metrics();
    let metrics = metrics.with_cold_start_metric(true);
    let recorder = metrics.clone();
    let mut service = PowertoolsLayer::new().with_hook(metrics).layer(service_fn(
        move |event: LambdaEvent<f64>| {
            let metrics = recorder.clone();
            async move {
                metrics.add_metric("Amount", event.payload, Unit::None)?;
                Ok::<_, MetricsError>(())
            }
        },
    ));
    for (amount, request_id) in [(10.0, "r1"), (20.0, "r2")] {
        service
            .call(LambdaEvent::new(amount, context(request_id)))
            .await
            .unwrap();
    }
    insta::assert_json_snapshot!(buffer.documents());
}

#[tokio::test]
async fn cold_start_function_name_can_be_overridden() {
    let (metrics, buffer) = metrics_with(|key| match key {
        "POWERTOOLS_METRICS_NAMESPACE" => Some("ns".into()),
        "POWERTOOLS_METRICS_FUNCTION_NAME" => Some("public-name".into()),
        _ => None,
    });
    let mut service = PowertoolsLayer::new()
        .with_hook(metrics.with_cold_start_metric(true))
        .layer(service_fn(|_: LambdaEvent<()>| async {
            Ok::<_, MetricsError>(())
        }));
    service
        .call(LambdaEvent::new((), context("r1")))
        .await
        .unwrap();
    let documents = buffer.documents();
    assert_eq!(documents[0]["function_name"], "public-name");
    assert!(documents[0].get("service").is_none());
}
