//! Checks the exact JSON the logger writes, using snapshots.
//!
//! Run `cargo insta review` after an intended change to the output format.

mod support;

use std::convert::Infallible;
use std::io;
use std::sync::Arc;

use lambda_runtime::{Context, LambdaEvent, service_fn};
use powertools_common::PowertoolsLayer;
use powertools_logger::LevelFilter;
use serde_json::Value;
use support::capture;
use tower_layer::Layer as _;
use tower_service::Service as _;

fn lambda_context(request_id: &str) -> Context {
    let config = lambda_runtime::Config {
        function_name: "orders-fn".into(),
        memory: 128,
        ..Default::default()
    };
    // `Context` is non-exhaustive, so it is built from the default and filled field by field.
    let mut ctx = Context::default();
    ctx.request_id = request_id.into();
    ctx.invoked_function_arn = "arn:aws:lambda:us-east-1:123456789012:function:orders-fn".into();
    ctx.xray_trace_id =
        Some("Root=1-5759e988-bd862e3fe1be46a994272793;Parent=53995c3f42cd8ad8;Sampled=1".into());
    ctx.env_config = Arc::new(config);
    ctx
}

#[test]
fn writes_core_keys_and_event_fields() {
    let lines = capture(LevelFilter::INFO, || {
        tracing::info!(order_id = "123", items = 3, paid = true, "processing order");
    });
    insta::assert_json_snapshot!(lines, {"[].location" => "[location]"});
}

#[test]
fn filters_by_level() {
    let lines = capture(LevelFilter::WARN, || {
        tracing::debug!("hidden");
        tracing::info!("hidden too");
        tracing::warn!("shown");
        tracing::error!(error = %io::Error::other("disk full"), "also shown");
    });
    let messages: Vec<_> = lines.iter().map(|l| l["message"].clone()).collect();
    assert_eq!(messages, vec!["shown", "also shown"]);
    assert_eq!(lines[1]["error"], "disk full");
    assert_eq!(lines[1]["level"], "ERROR");
}

#[test]
fn reserved_keys_cannot_be_overwritten() {
    let lines = capture(LevelFilter::INFO, || {
        tracing::info!(service = "spoofed", level = "fake", "hello");
    });
    assert_eq!(lines[0]["service"], "orders");
    assert_eq!(lines[0]["level"], "INFO");
}

#[test]
fn runtime_spans_are_left_out_and_user_spans_are_kept() {
    let lines = capture(LevelFilter::INFO, || {
        let runtime = tracing::info_span!("Lambda runtime invoke", requestId = "abc");
        let _runtime = runtime.enter();
        let user = tracing::info_span!("checkout", cart_id = 42);
        let _user = user.enter();
        tracing::info!("inside");
    });
    assert!(lines[0].get("requestId").is_none());
    assert_eq!(lines[0]["cart_id"], 42);
}

#[test]
fn invocation_context_and_cold_start_reach_every_line() {
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread().build() else {
        unreachable!("a current-thread tokio runtime always builds");
    };

    let lines = capture(LevelFilter::INFO, || {
        runtime.block_on(async {
            let mut service =
                PowertoolsLayer::new().layer(service_fn(|event: LambdaEvent<Value>| async move {
                    tracing::info!(order_id = "123", "processing order");
                    Ok::<_, Infallible>(event.payload)
                }));
            for request_id in ["req-1", "req-2"] {
                let event = LambdaEvent::new(Value::Null, lambda_context(request_id));
                let _ = service.call(event).await;
            }
        });
    });

    insta::assert_json_snapshot!(lines, {"[].location" => "[location]"});
}

#[test]
fn library_debug_logs_are_left_out_at_debug_level() {
    let buffer = support::Buffer::default();
    let logger = powertools_logger::Logger::from_lookup(|key| match key {
        "POWERTOOLS_SERVICE_NAME" => Some("orders".into()),
        "POWERTOOLS_LOG_LEVEL" => Some("DEBUG".into()),
        _ => None,
    });
    let layer = powertools_logger::PowertoolsJsonLayer::new(logger.service())
        .with_writer(buffer.clone())
        .with_clock(support::fixed_clock);
    let subscriber =
        tracing_subscriber::layer::SubscriberExt::with(tracing_subscriber::registry(), {
            use tracing_subscriber::Layer as _;
            layer.with_filter(logger.filter())
        });
    tracing::subscriber::with_default(subscriber, || {
        tracing::debug!(target: "hyper_util::client::legacy::pool", "pooling idle connection");
        tracing::debug!(target: "lambda_runtime::runtime", "received invocation");
        tracing::warn!(target: "hyper_util::client::legacy::pool", "connection reset");
        tracing::debug!("function debug log");
    });
    let messages: Vec<_> = buffer
        .lines()
        .iter()
        .map(|l| l["message"].clone())
        .collect();
    assert_eq!(messages, vec!["connection reset", "function debug log"]);
}
