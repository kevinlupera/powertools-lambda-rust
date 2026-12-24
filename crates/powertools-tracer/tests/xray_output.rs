//! End-to-end tests: invocations through `PowertoolsLayer` with the tracer, checked against the
//! X-Ray subsegment documents they produce.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use lambda_runtime::{Context, Error, LambdaEvent, service_fn};
use powertools_common::PowertoolsLayer;
use powertools_tracer::{MemoryEmitter, Tracer, put_annotation, put_metadata};
use serde_json::{Value, json};
use tower_layer::Layer as _;
use tower_service::Service as _;
use tracing_subscriber::prelude::*;

const HEADER: &str = "Root=1-5759e988-bd862e3fe1be46a994272793;Parent=53995c3f42cd8ad8;Sampled=1";

/// A tracer for service `payment`, sending to memory, with a clock that ticks 0.25 s a call.
fn tracer() -> (Tracer, MemoryEmitter) {
    let emitter = MemoryEmitter::new();
    let ticks = Arc::new(AtomicU64::new(0));
    let tracer = Tracer::from_lookup(|key| match key {
        "POWERTOOLS_SERVICE_NAME" => Some("payment".into()),
        _ => None,
    })
    .with_emitter(emitter.clone())
    .with_clock(move || {
        #[expect(clippy::cast_precision_loss, reason = "small test counter")]
        let tick = ticks.fetch_add(1, Ordering::Relaxed) as f64;
        1_798_000_200.0 + tick * 0.25
    });
    (tracer, emitter)
}

fn context(request_id: &str, header: Option<&str>) -> Context {
    let mut ctx = Context::default();
    ctx.request_id = request_id.into();
    ctx.invoked_function_arn = "arn:aws:lambda:us-east-1:123456789012:function:payment".into();
    ctx.xray_trace_id = header.map(str::to_string);
    ctx
}

#[tracing::instrument(skip_all, fields(annotation.payment_id = %id, metadata.amount = 42))]
async fn charge(id: &str) {
    put_annotation("Gateway", "stripe");
    put_metadata("response", json!({"status": "paid"}));
}

async fn handler(event: LambdaEvent<Value>) -> Result<Value, Error> {
    if event.payload["fail"] == true {
        return Err("card declined".into());
    }
    charge("ch_123").await;
    Ok(json!({"ok": true}))
}

/// Runs each `(request_id, header, payload)` through one service and returns the documents.
async fn run(tracer: Tracer, invocations: &[(&str, Option<&str>, Value)]) {
    let mut service = PowertoolsLayer::new()
        .with_hook(tracer)
        .layer(service_fn(handler));
    for (request_id, header, payload) in invocations {
        let event = LambdaEvent::new(payload.clone(), context(request_id, *header));
        let _ = service.call(event).await;
    }
}

/// Replaces the random ids so documents can be compared.
fn redact(documents: Vec<Value>) -> Vec<Value> {
    let mut ids = Vec::<String>::new();
    let mut name_of = |id: &str| {
        let index = ids.iter().position(|known| known == id).unwrap_or_else(|| {
            ids.push(id.to_string());
            ids.len() - 1
        });
        format!("[id {index}]")
    };
    documents
        .into_iter()
        .map(|mut doc| {
            for key in ["id", "parent_id"] {
                if let Some(id) = doc[key].as_str().map(str::to_string) {
                    if id != "53995c3f42cd8ad8" {
                        doc[key] = Value::from(name_of(&id));
                    }
                }
            }
            if let Some(exceptions) = doc.pointer_mut("/cause/exceptions/0/id") {
                *exceptions = Value::from("[exception id]");
            }
            doc
        })
        .collect()
}

#[tokio::test]
async fn sampled_invocations_produce_handler_and_child_subsegments() {
    let (tracer, emitter) = tracer();
    let subscriber = tracing_subscriber::registry().with(tracer.layer());
    let _guard = tracing::subscriber::set_default(subscriber);
    run(
        tracer,
        &[
            ("req-1", Some(HEADER), json!({})),
            ("req-2", Some(HEADER), json!({"fail": true})),
        ],
    )
    .await;
    insta::assert_json_snapshot!(redact(emitter.documents()));
}

#[tokio::test]
async fn unsampled_or_missing_header_sends_nothing() {
    let (tracer, emitter) = tracer();
    let subscriber = tracing_subscriber::registry().with(tracer.layer());
    let _guard = tracing::subscriber::set_default(subscriber);
    run(
        tracer,
        &[
            ("req-1", None, json!({})),
            (
                "req-2",
                Some("Root=1-5759e988-bd862e3fe1be46a994272793;Parent=53995c3f42cd8ad8;Sampled=0"),
                json!({}),
            ),
        ],
    )
    .await;
    assert_eq!(emitter.documents().len(), 0);
}

#[tokio::test]
async fn errors_are_not_captured_as_metadata_when_turned_off() {
    let (tracer, emitter) = tracer();
    let tracer = tracer.with_capture_error(false);
    let subscriber = tracing_subscriber::registry().with(tracer.layer());
    let _guard = tracing::subscriber::set_default(subscriber);
    run(tracer, &[("req-1", Some(HEADER), json!({"fail": true}))]).await;
    let documents = emitter.documents();
    assert_eq!(documents.len(), 1);
    assert_eq!(documents[0]["fault"], true);
    assert_eq!(documents[0].get("metadata"), None);
}

#[tokio::test]
async fn outside_lambda_the_tracer_is_off() {
    let tracer = Tracer::from_lookup(|key| match key {
        "AWS_XRAY_DAEMON_ADDRESS" => Some("127.0.0.1:2000".into()),
        _ => None,
    });
    assert!(!tracer.is_enabled());
    let disabled = Tracer::from_lookup(|key| match key {
        "AWS_LAMBDA_FUNCTION_NAME" => Some("payment".into()),
        "AWS_XRAY_DAEMON_ADDRESS" => Some("127.0.0.1:2000".into()),
        "POWERTOOLS_TRACE_DISABLED" => Some("true".into()),
        _ => None,
    });
    assert!(!disabled.is_enabled());
    assert!(!disabled.with_emitter(MemoryEmitter::new()).is_enabled());
}

#[tokio::test]
async fn spans_outside_an_invocation_and_library_spans_are_ignored() {
    let (tracer, emitter) = tracer();
    let subscriber = tracing_subscriber::registry().with(tracer.layer());
    let _guard = tracing::subscriber::set_default(subscriber);
    tracing::info_span!("startup").in_scope(|| put_annotation("Ignored", true));
    let mut service = PowertoolsLayer::new().with_hook(tracer).layer(service_fn(
        |_event: LambdaEvent<Value>| async {
            tracing::info_span!(target: "hyper_util::client", "pool").in_scope(|| ());
            Ok::<_, Error>(Value::Null)
        },
    ));
    let _ = service
        .call(LambdaEvent::new(
            Value::Null,
            context("req-1", Some(HEADER)),
        ))
        .await;
    let names: Vec<_> = emitter
        .documents()
        .iter()
        .map(|doc| doc["name"].clone())
        .collect();
    assert_eq!(names, vec![Value::from("## handler")]);
}
