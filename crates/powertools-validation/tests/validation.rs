//! Schemas and envelopes against real event shapes.

use std::io::Write as _;

use base64::Engine as _;

use lambda_runtime::{Context, Error, LambdaEvent, service_fn};
use powertools_validation::{
    Schema, SchemaValidationError, ValidationError, ValidationLayer, Validator, envelopes,
};
use serde_json::{Value, json};
use tower_layer::Layer as _;
use tower_service::Service as _;

fn order_schema() -> Schema {
    let Ok(schema) = Schema::new(&json!({
        "$schema": "http://json-schema.org/draft-07/schema#",
        "type": "object",
        "required": ["order_id", "amount"],
        "properties": {
            "order_id": {"type": "string", "pattern": "^o-[0-9]+$"},
            "amount": {"type": "number", "exclusiveMinimum": 0},
            "items": {"type": "array", "items": {"type": "object", "required": ["sku"]}}
        }
    })) else {
        unreachable!("the test schema is valid");
    };
    schema
}

fn schema_error(result: Result<Value, ValidationError>) -> Box<SchemaValidationError> {
    let Err(ValidationError::Schema(error)) = result else {
        unreachable!("expected a schema error, got {result:?}");
    };
    error
}

#[test]
fn errors_name_the_path_rule_and_value() {
    let validator = Validator::new(order_schema());
    let error = schema_error(validator.validate(&json!({
        "order_id": "o-1", "amount": 3, "items": [{"sku": "a"}, {"qty": 1}]
    })));
    assert_eq!(error.path, ["items", "1"]);
    assert_eq!(error.rule, "required");
    assert_eq!(error.value, json!({"qty": 1}));
    insta::assert_snapshot!(error.to_string());

    let many = schema_error(validator.validate(&json!({"order_id": "x", "amount": -1})));
    assert_eq!(many.errors.len(), 2);
}

#[test]
fn api_gateway_sns_and_eventbridge_envelopes() {
    let body = json!({"order_id": "o-7", "amount": 9.5}).to_string();
    for envelope in [envelopes::API_GATEWAY_REST, envelopes::API_GATEWAY_HTTP] {
        let validator = Validator::new(order_schema())
            .with_envelope(envelope)
            .unwrap();
        let data = validator
            .validate(&json!({"body": body, "headers": {}}))
            .unwrap();
        assert_eq!(data["order_id"], "o-7");
        let bad = validator.validate(&json!({"body": "{\"order_id\": \"o-7\"}"}));
        assert_eq!(schema_error(bad).rule, "required");
    }

    let sns = Validator::new(order_schema())
        .with_envelope(envelopes::SNS)
        .unwrap();
    let event = json!({"Records": [{"EventSource": "aws:sns", "Sns": {"Message": body}}]});
    assert_eq!(sns.validate(&event).unwrap()["amount"], 9.5);

    let eventbridge = Validator::new(order_schema())
        .with_envelope(envelopes::EVENTBRIDGE)
        .unwrap();
    let event = json!({"version": "0", "detail-type": "OrderPlaced", "source": "shop",
                       "detail": {"order_id": "o-1", "amount": 1}});
    assert_eq!(
        eventbridge.validate(&event).unwrap(),
        json!({"order_id": "o-1", "amount": 1})
    );
}

#[test]
fn list_envelopes_check_every_record() {
    let sqs = Validator::new(order_schema())
        .with_envelope(envelopes::SQS)
        .unwrap();
    let event = json!({"Records": [
        {"messageId": "1", "body": json!({"order_id": "o-1", "amount": 1}).to_string()},
        {"messageId": "2", "body": json!({"order_id": "nope", "amount": 1}).to_string()}
    ]});
    let error = schema_error(sqs.validate(&event));
    assert_eq!(error.path, ["1", "order_id"]);
    assert_eq!(error.rule, "pattern");

    let kinesis = Validator::new(order_schema())
        .with_envelope(envelopes::KINESIS_DATA_STREAM)
        .unwrap();
    // base64 of {"order_id":"o-2","amount":4}
    let event =
        json!({"Records": [{"kinesis": {"data": "eyJvcmRlcl9pZCI6Im8tMiIsImFtb3VudCI6NH0="}}]});
    assert_eq!(
        kinesis.validate(&event).unwrap(),
        json!([{"order_id": "o-2", "amount": 4}])
    );
}

#[test]
fn cloudwatch_logs_envelope_decompresses_log_events() {
    let line = Schema::new(&json!({"type": "object", "required": ["id", "message"]})).unwrap();
    let validator = Validator::new(line)
        .with_envelope(envelopes::CLOUDWATCH_LOGS)
        .unwrap();
    let payload = json!({"messageType": "DATA_MESSAGE", "logGroup": "/aws/lambda/x",
        "logEvents": [{"id": "1", "timestamp": 1, "message": "hello"}]});
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(payload.to_string().as_bytes()).unwrap();
    let data = base64::engine::general_purpose::STANDARD.encode(gz.finish().unwrap());
    let events = validator
        .validate(&json!({"awslogs": {"data": data}}))
        .unwrap();
    assert_eq!(events[0]["message"], "hello");
}

#[test]
fn bad_schemas_and_envelopes_are_rejected_up_front() {
    assert!(matches!(
        Schema::new(&json!({"type": "not-a-type"})),
        Err(ValidationError::InvalidSchema(_))
    ));
    assert!(matches!(
        Schema::from_json("{"),
        Err(ValidationError::InvalidSchema(_))
    ));
    assert!(matches!(
        Validator::new(order_schema()).with_envelope("Records[?x]"),
        Err(ValidationError::InvalidEnvelope(_))
    ));
}

#[tokio::test]
async fn the_layer_checks_events_and_responses() {
    let response_schema = Schema::new(&json!({"type": "object", "required": ["status"]})).unwrap();
    let mut service = ValidationLayer::new()
        .inbound(
            Validator::new(order_schema())
                .with_envelope(envelopes::EVENTBRIDGE)
                .unwrap(),
        )
        .outbound(Validator::new(response_schema))
        .layer(service_fn(|event: LambdaEvent<Value>| async move {
            if event.payload["detail"]["amount"] == 13 {
                return Ok::<_, Error>(json!({"oops": true}));
            }
            Ok(json!({"status": "accepted"}))
        }));
    let call = |detail: Value| LambdaEvent::new(json!({"detail": detail}), Context::default());

    let ok = service
        .call(call(json!({"order_id": "o-1", "amount": 2})))
        .await
        .unwrap();
    assert_eq!(ok, json!({"status": "accepted"}));

    let rejected = service
        .call(call(json!({"order_id": "o-1"})))
        .await
        .unwrap_err();
    assert!(rejected.to_string().starts_with("Failed schema validation"));

    let bad_response = service
        .call(call(json!({"order_id": "o-1", "amount": 13})))
        .await
        .unwrap_err();
    assert!(bad_response.to_string().contains("status"));
}
