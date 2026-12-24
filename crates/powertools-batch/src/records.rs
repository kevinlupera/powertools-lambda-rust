//! The records Lambda delivers in batches. Fields not modeled here are kept in `other`.

use std::collections::HashMap;

use base64::Engine as _;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// A record that can be reported as failed.
pub trait BatchRecord {
    /// The id Lambda expects in `batchItemFailures`: the SQS `messageId`, or the Kinesis and
    /// DynamoDB Streams sequence number.
    fn item_identifier(&self) -> Option<&str>;

    /// The SQS FIFO message group, if any.
    fn message_group_id(&self) -> Option<&str> {
        None
    }
}

/// An SQS event.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SqsEvent {
    /// The messages.
    #[serde(rename = "Records")]
    pub records: Vec<SqsRecord>,
}

/// One SQS message.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SqsRecord {
    /// Message id; the failure identifier.
    #[serde(default)]
    pub message_id: Option<String>,
    /// Receipt handle.
    #[serde(default)]
    pub receipt_handle: Option<String>,
    /// Message body.
    #[serde(default)]
    pub body: Option<String>,
    /// System attributes, such as `MessageGroupId` and `ApproximateReceiveCount`.
    #[serde(default)]
    pub attributes: HashMap<String, String>,
    /// Message attributes as sent.
    #[serde(default)]
    pub message_attributes: Map<String, Value>,
    /// Queue ARN.
    #[serde(default, rename = "eventSourceARN")]
    pub event_source_arn: Option<String>,
    /// Everything else in the record.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl SqsRecord {
    /// The body parsed as JSON.
    ///
    /// # Errors
    ///
    /// When the body is missing or not JSON for `T`.
    pub fn json<T: DeserializeOwned>(&self) -> Result<T, serde_json::Error> {
        serde_json::from_str(self.body.as_deref().unwrap_or("null"))
    }
}

impl BatchRecord for SqsRecord {
    fn item_identifier(&self) -> Option<&str> {
        self.message_id.as_deref()
    }

    fn message_group_id(&self) -> Option<&str> {
        self.attributes.get("MessageGroupId").map(String::as_str)
    }
}

/// A Kinesis Data Streams event.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct KinesisEvent {
    /// The records.
    #[serde(rename = "Records")]
    pub records: Vec<KinesisRecord>,
}

/// One Kinesis record.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KinesisRecord {
    /// The Kinesis part of the record.
    pub kinesis: KinesisData,
    /// Event id.
    #[serde(default, rename = "eventID")]
    pub event_id: Option<String>,
    /// Stream ARN.
    #[serde(default, rename = "eventSourceARN")]
    pub event_source_arn: Option<String>,
    /// Everything else in the record.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// The data of a Kinesis record.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KinesisData {
    /// Partition key.
    #[serde(default)]
    pub partition_key: String,
    /// Sequence number; the failure identifier.
    pub sequence_number: String,
    /// Payload, base64-encoded as Lambda sends it.
    #[serde(default)]
    pub data: String,
    /// Everything else in the Kinesis data.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl KinesisRecord {
    /// The payload, base64-decoded.
    ///
    /// # Errors
    ///
    /// When `data` is not valid base64.
    pub fn data(&self) -> Result<Vec<u8>, base64::DecodeError> {
        base64::engine::general_purpose::STANDARD.decode(&self.kinesis.data)
    }

    /// The payload, base64-decoded and parsed as JSON.
    ///
    /// # Errors
    ///
    /// When `data` is not base64, or not JSON for `T`.
    pub fn json<T: DeserializeOwned>(&self) -> Result<T, Box<dyn std::error::Error + Send + Sync>> {
        Ok(serde_json::from_slice(&self.data()?)?)
    }
}

impl BatchRecord for KinesisRecord {
    fn item_identifier(&self) -> Option<&str> {
        Some(self.kinesis.sequence_number.as_str()).filter(|s| !s.is_empty())
    }
}

/// A DynamoDB Streams event.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DynamoDbEvent {
    /// The records.
    #[serde(rename = "Records")]
    pub records: Vec<DynamoDbRecord>,
}

/// One DynamoDB Streams record.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamoDbRecord {
    /// `INSERT`, `MODIFY` or `REMOVE`.
    #[serde(default)]
    pub event_name: Option<String>,
    /// Event id.
    #[serde(default, rename = "eventID")]
    pub event_id: Option<String>,
    /// The change.
    pub dynamodb: DynamoDbChange,
    /// Stream ARN.
    #[serde(default, rename = "eventSourceARN")]
    pub event_source_arn: Option<String>,
    /// Everything else in the record.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// The change in a DynamoDB Streams record, with items in DynamoDB JSON
/// (`{"id": {"S": "1"}}`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct DynamoDbChange {
    /// Key attributes.
    #[serde(default)]
    pub keys: Map<String, Value>,
    /// The item after the change, when the stream includes it.
    #[serde(default)]
    pub new_image: Option<Map<String, Value>>,
    /// The item before the change, when the stream includes it.
    #[serde(default)]
    pub old_image: Option<Map<String, Value>>,
    /// Sequence number; the failure identifier.
    #[serde(default)]
    pub sequence_number: Option<String>,
    /// Everything else in the change.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl BatchRecord for DynamoDbRecord {
    fn item_identifier(&self) -> Option<&str> {
        self.dynamodb.sequence_number.as_deref()
    }
}

/// The partial batch response Lambda reads when the event source mapping has
/// `ReportBatchItemFailures` turned on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchResponse {
    /// Records to retry; empty when every record succeeded.
    pub batch_item_failures: Vec<BatchItemFailure>,
}

/// One failed record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchItemFailure {
    /// The record's identifier.
    pub item_identifier: String,
}
