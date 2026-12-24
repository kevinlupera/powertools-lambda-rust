//! Batch processing against real event shapes.

use std::sync::Mutex;
use std::time::Duration;

use powertools_batch::{
    BatchError, BatchProcessor, DynamoDbEvent, KinesisEvent, SqsEvent, SqsFifoProcessor, SqsRecord,
};
use serde_json::{Value, json};

fn sqs_event(bodies: &[&str], groups: Option<&[&str]>) -> SqsEvent {
    let records: Vec<Value> = bodies
        .iter()
        .enumerate()
        .map(|(i, body)| {
            let mut attributes =
                json!({"ApproximateReceiveCount": "1", "SentTimestamp": "1798113600000"});
            if let Some(groups) = groups {
                attributes["MessageGroupId"] = json!(groups[i]);
            }
            json!({
                "messageId": format!("msg-{i}"),
                "receiptHandle": format!("handle-{i}"),
                "body": body,
                "attributes": attributes,
                "messageAttributes": {},
                "md5OfBody": "x",
                "eventSource": "aws:sqs",
                "eventSourceARN": "arn:aws:sqs:us-east-1:123456789012:orders",
                "awsRegion": "us-east-1"
            })
        })
        .collect();
    let Ok(event) = serde_json::from_value(json!({"Records": records})) else {
        unreachable!("the test event is valid");
    };
    event
}

async fn charge(record: SqsRecord) -> Result<(), String> {
    let order: Value = record.json().map_err(|e| e.to_string())?;
    if order["amount"].as_f64().unwrap_or(0.0) <= 0.0 {
        return Err(format!("invalid amount in {}", order["id"]));
    }
    Ok(())
}

#[tokio::test]
async fn only_failed_records_are_reported() {
    let event = sqs_event(
        &[
            r#"{"id": 1, "amount": 10}"#,
            r#"{"id": 2, "amount": 0}"#,
            "not json",
            r#"{"id": 4, "amount": 5}"#,
        ],
        None,
    );
    let response = BatchProcessor::new()
        .process(event.records, charge)
        .await
        .unwrap();
    insta::assert_json_snapshot!(response);
}

#[tokio::test]
async fn a_batch_where_everything_fails_is_an_error_unless_turned_off() {
    let event = sqs_event(&["bad", "worse"], None);
    let result = BatchProcessor::new()
        .process(event.records.clone(), charge)
        .await;
    assert!(matches!(
        result,
        Err(BatchError::AllRecordsFailed { count: 2, .. })
    ));
    let response = BatchProcessor::new()
        .raise_on_entire_batch_failure(false)
        .process(event.records, charge)
        .await
        .unwrap();
    assert_eq!(response.batch_item_failures.len(), 2);
    let empty = BatchProcessor::new()
        .process(Vec::<SqsRecord>::new(), charge)
        .await
        .unwrap();
    assert_eq!(empty.batch_item_failures.len(), 0);
}

#[tokio::test]
async fn concurrent_processing_reports_failures_in_record_order() {
    let bodies: Vec<String> = (0..20)
        .map(|i| json!({"id": i, "amount": i32::from(i % 3 != 0)}).to_string())
        .collect();
    let refs: Vec<&str> = bodies.iter().map(String::as_str).collect();
    let event = sqs_event(&refs, None);
    let running = Mutex::new((0_usize, 0_usize));
    let response = BatchProcessor::new()
        .with_concurrency(5)
        .process(event.records, |record| {
            let running = &running;
            async move {
                {
                    let mut r = running.lock().unwrap();
                    r.0 += 1;
                    r.1 = r.1.max(r.0);
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
                running.lock().unwrap().0 -= 1;
                charge(record).await
            }
        })
        .await
        .unwrap();
    let ids: Vec<String> = response
        .batch_item_failures
        .into_iter()
        .map(|f| f.item_identifier)
        .collect();
    assert_eq!(
        ids,
        [
            "msg-0", "msg-3", "msg-6", "msg-9", "msg-12", "msg-15", "msg-18"
        ]
    );
    assert!(running.lock().unwrap().1 > 1, "records should overlap");
}

#[tokio::test]
async fn fifo_stops_at_the_first_failure() {
    let event = sqs_event(
        &[
            r#"{"id": 1, "amount": 1}"#,
            r#"{"id": 2, "amount": 0}"#,
            r#"{"id": 3, "amount": 1}"#,
            r#"{"id": 4, "amount": 1}"#,
        ],
        Some(&["a", "a", "b", "a"]),
    );
    let seen = Mutex::new(Vec::new());
    let response = SqsFifoProcessor::new()
        .process(event.records.clone(), |record| {
            seen.lock()
                .unwrap()
                .push(record.message_id.clone().unwrap_or_default());
            charge(record)
        })
        .await
        .unwrap();
    let ids: Vec<_> = response
        .batch_item_failures
        .iter()
        .map(|f| f.item_identifier.as_str())
        .collect();
    assert_eq!(ids, ["msg-1", "msg-2", "msg-3"]);
    assert_eq!(*seen.lock().unwrap(), ["msg-0", "msg-1"]);

    // With skip_group_on_error, group b keeps going; only group a's later message waits.
    let response = SqsFifoProcessor::new()
        .skip_group_on_error(true)
        .process(event.records, charge)
        .await
        .unwrap();
    let ids: Vec<_> = response
        .batch_item_failures
        .iter()
        .map(|f| f.item_identifier.as_str())
        .collect();
    assert_eq!(ids, ["msg-1", "msg-3"]);
}

#[tokio::test]
async fn kinesis_records_use_the_sequence_number() {
    let event: KinesisEvent = serde_json::from_value(json!({"Records": [
        {"kinesis": {"kinesisSchemaVersion": "1.0", "partitionKey": "p", "sequenceNumber": "4954",
                     "data": "eyJ0ZW1wIjogMjF9", "approximateArrivalTimestamp": 1_798_113_600.5},
         "eventSource": "aws:kinesis", "eventVersion": "1.0", "eventID": "shardId-000:4954",
         "eventName": "aws:kinesis:record", "awsRegion": "us-east-1",
         "eventSourceARN": "arn:aws:kinesis:us-east-1:123456789012:stream/sensors"},
        {"kinesis": {"partitionKey": "p", "sequenceNumber": "4955", "data": "bm90IGpzb24="},
         "eventID": "shardId-000:4955"}
    ]}))
    .unwrap();
    assert_eq!(
        event.records[0].json::<Value>().unwrap(),
        json!({"temp": 21})
    );
    let response = BatchProcessor::new()
        .process(event.records, |record| async move {
            record
                .json::<Value>()
                .map(|_| ())
                .map_err(|e| e.to_string())
        })
        .await
        .unwrap();
    assert_eq!(response.batch_item_failures[0].item_identifier, "4955");
    assert_eq!(response.batch_item_failures.len(), 1);
}

#[tokio::test]
async fn dynamodb_stream_records_use_the_sequence_number() {
    let event: DynamoDbEvent = serde_json::from_value(json!({"Records": [
        {"eventID": "1", "eventName": "INSERT", "eventVersion": "1.1", "eventSource": "aws:dynamodb",
         "awsRegion": "us-east-1",
         "dynamodb": {"Keys": {"id": {"S": "a"}}, "NewImage": {"id": {"S": "a"}, "qty": {"N": "2"}},
                      "SequenceNumber": "111", "SizeBytes": 26, "StreamViewType": "NEW_IMAGE"},
         "eventSourceARN": "arn:aws:dynamodb:us-east-1:123456789012:table/orders/stream/2026"},
        {"eventID": "2", "eventName": "REMOVE",
         "dynamodb": {"Keys": {"id": {"S": "b"}}, "SequenceNumber": "222"}}
    ]}))
    .unwrap();
    let response = BatchProcessor::new()
        .process(event.records, |record| async move {
            if record.event_name.as_deref() == Some("REMOVE") {
                Err("deletes are not allowed")
            } else {
                Ok(())
            }
        })
        .await
        .unwrap();
    assert_eq!(response.batch_item_failures[0].item_identifier, "222");
}

#[tokio::test]
async fn a_failed_record_without_an_id_fails_the_batch() {
    let mut event = sqs_event(&[r#"{"id": 1, "amount": 1}"#, "bad"], None);
    event.records[1].message_id = None;
    let result = BatchProcessor::new().process(event.records, charge).await;
    assert!(matches!(
        result,
        Err(BatchError::MissingIdentifier { index: 1 })
    ));
}
