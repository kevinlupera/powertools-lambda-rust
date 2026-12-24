use std::collections::HashMap;

use aws_sdk_dynamodb::Client;
use aws_sdk_dynamodb::operation::put_item::PutItemError;
use aws_sdk_dynamodb::types::{AttributeValue, ReturnValuesOnConditionCheckFailure};

use crate::record::{DataRecord, Status};
use crate::store::{PersistenceStore, PutOutcome, StoreError};

/// Condition for taking the lock, the same as Powertools: no record, an expired record, or an
/// in-progress record past its invocation deadline.
const LOCK_CONDITION: &str = "attribute_not_exists(#id) OR #expiry < :now OR \
(#status = :inprogress AND attribute_exists(#in_progress_expiry) AND #in_progress_expiry < :now_in_millis)";

/// Keeps idempotency records in a DynamoDB table with the Powertools layout, so functions in
/// Python, TypeScript and Rust can share it.
///
/// The table needs a string partition key named `id` (or your `key_attr`), and TTL turned on
/// for the `expiration` attribute. With [`sort_key_attr`](DynamoDbStoreBuilder::sort_key_attr),
/// the partition key holds `idempotency#<function>` and the sort key holds the idempotency key.
///
/// ```no_run
/// use powertools_idempotency::{DynamoDbStore, Idempotency};
///
/// # async fn run() {
/// let config = aws_config::load_defaults(aws_config::BehaviorVersion::latest()).await;
/// let store = DynamoDbStore::builder(aws_sdk_dynamodb::Client::new(&config), "IdempotencyTable").build();
/// let idempotency = Idempotency::new(store);
/// # }
/// ```
#[derive(Debug, Clone)]
pub struct DynamoDbStore {
    client: Client,
    table: String,
    key_attr: String,
    sort_key_attr: Option<String>,
    static_pk_value: String,
    expiry_attr: String,
    in_progress_expiry_attr: String,
    status_attr: String,
    data_attr: String,
    validation_key_attr: String,
}

/// Builder for [`DynamoDbStore`]; every attribute name defaults to Powertools'.
#[derive(Debug, Clone)]
pub struct DynamoDbStoreBuilder {
    store: DynamoDbStore,
}

impl DynamoDbStore {
    /// Starts a store for `table` with the default attribute names.
    #[must_use]
    pub fn builder(client: Client, table: impl Into<String>) -> DynamoDbStoreBuilder {
        let function = std::env::var("AWS_LAMBDA_FUNCTION_NAME").unwrap_or_default();
        DynamoDbStoreBuilder {
            store: Self {
                client,
                table: table.into(),
                key_attr: "id".into(),
                sort_key_attr: None,
                static_pk_value: format!("idempotency#{function}"),
                expiry_attr: "expiration".into(),
                in_progress_expiry_attr: "in_progress_expiration".into(),
                status_attr: "status".into(),
                data_attr: "data".into(),
                validation_key_attr: "validation".into(),
            },
        }
    }

    /// Loads the AWS configuration from the environment (region, credentials, and
    /// `AWS_ENDPOINT_URL` for emulators) and builds a store with the default attributes.
    pub async fn from_env(table: impl Into<String>) -> Self {
        let config = aws_config::load_defaults(aws_config::BehaviorVersion::latest()).await;
        Self::builder(Client::new(&config), table).build()
    }

    fn key(&self, idempotency_key: &str) -> HashMap<String, AttributeValue> {
        let mut key = HashMap::new();
        match &self.sort_key_attr {
            Some(sort_key) => {
                key.insert(
                    self.key_attr.clone(),
                    AttributeValue::S(self.static_pk_value.clone()),
                );
                key.insert(sort_key.clone(), AttributeValue::S(idempotency_key.into()));
            }
            None => {
                key.insert(
                    self.key_attr.clone(),
                    AttributeValue::S(idempotency_key.into()),
                );
            }
        }
        key
    }

    fn item(&self, record: &DataRecord) -> HashMap<String, AttributeValue> {
        let mut item = self.key(&record.key);
        item.insert(
            self.status_attr.clone(),
            AttributeValue::S(record.status.as_str().into()),
        );
        item.insert(
            self.expiry_attr.clone(),
            AttributeValue::N(record.expiration.to_string()),
        );
        if let Some(deadline) = record.in_progress_expiration {
            item.insert(
                self.in_progress_expiry_attr.clone(),
                AttributeValue::N(deadline.to_string()),
            );
        }
        if let Some(data) = &record.data {
            item.insert(self.data_attr.clone(), AttributeValue::S(data.clone()));
        }
        if let Some(validation) = &record.validation {
            item.insert(
                self.validation_key_attr.clone(),
                AttributeValue::S(validation.clone()),
            );
        }
        item
    }

    fn record(&self, item: &HashMap<String, AttributeValue>) -> Option<DataRecord> {
        let text = |name: &str| item.get(name).and_then(|v| v.as_s().ok()).cloned();
        let number = |name: &str| {
            item.get(name)
                .and_then(|v| v.as_n().ok())
                .and_then(|n| n.split('.').next().and_then(|i| i.parse::<u64>().ok()))
        };
        let key_attr = self.sort_key_attr.as_deref().unwrap_or(&self.key_attr);
        Some(DataRecord {
            key: text(key_attr)?,
            status: Status::parse(&text(&self.status_attr)?)?,
            expiration: number(&self.expiry_attr)?,
            in_progress_expiration: number(&self.in_progress_expiry_attr),
            data: text(&self.data_attr),
            validation: text(&self.validation_key_attr),
        })
    }
}

impl DynamoDbStoreBuilder {
    /// Partition key attribute. Default `id`.
    #[must_use]
    pub fn key_attr(mut self, name: impl Into<String>) -> Self {
        self.store.key_attr = name.into();
        self
    }

    /// Uses a composite primary key: the idempotency key goes in this sort key attribute.
    #[must_use]
    pub fn sort_key_attr(mut self, name: impl Into<String>) -> Self {
        self.store.sort_key_attr = Some(name.into());
        self
    }

    /// Partition key value with a sort key. Default `idempotency#<AWS_LAMBDA_FUNCTION_NAME>`.
    #[must_use]
    pub fn static_pk_value(mut self, value: impl Into<String>) -> Self {
        self.store.static_pk_value = value.into();
        self
    }

    /// Expiry attribute, also the table's TTL attribute. Default `expiration`.
    #[must_use]
    pub fn expiry_attr(mut self, name: impl Into<String>) -> Self {
        self.store.expiry_attr = name.into();
        self
    }

    /// In-progress deadline attribute. Default `in_progress_expiration`.
    #[must_use]
    pub fn in_progress_expiry_attr(mut self, name: impl Into<String>) -> Self {
        self.store.in_progress_expiry_attr = name.into();
        self
    }

    /// Status attribute. Default `status`.
    #[must_use]
    pub fn status_attr(mut self, name: impl Into<String>) -> Self {
        self.store.status_attr = name.into();
        self
    }

    /// Response attribute. Default `data`.
    #[must_use]
    pub fn data_attr(mut self, name: impl Into<String>) -> Self {
        self.store.data_attr = name.into();
        self
    }

    /// Payload validation hash attribute. Default `validation`.
    #[must_use]
    pub fn validation_key_attr(mut self, name: impl Into<String>) -> Self {
        self.store.validation_key_attr = name.into();
        self
    }

    /// Finishes the store.
    #[must_use]
    pub fn build(self) -> DynamoDbStore {
        self.store
    }
}

impl PersistenceStore for DynamoDbStore {
    async fn put_in_progress(
        &self,
        record: &DataRecord,
        now_ms: u64,
    ) -> Result<PutOutcome, StoreError> {
        let result = self
            .client
            .put_item()
            .table_name(&self.table)
            .set_item(Some(self.item(record)))
            .condition_expression(LOCK_CONDITION)
            .expression_attribute_names("#id", &self.key_attr)
            .expression_attribute_names("#expiry", &self.expiry_attr)
            .expression_attribute_names("#status", &self.status_attr)
            .expression_attribute_names("#in_progress_expiry", &self.in_progress_expiry_attr)
            .expression_attribute_values(":now", AttributeValue::N((now_ms / 1000).to_string()))
            .expression_attribute_values(":now_in_millis", AttributeValue::N(now_ms.to_string()))
            .expression_attribute_values(
                ":inprogress",
                AttributeValue::S(Status::InProgress.as_str().into()),
            )
            .return_values_on_condition_check_failure(ReturnValuesOnConditionCheckFailure::AllOld)
            .send()
            .await;
        match result {
            Ok(_) => Ok(PutOutcome::Saved),
            Err(error) => match error.as_service_error() {
                Some(PutItemError::ConditionalCheckFailedException(failed)) => Ok(
                    PutOutcome::Exists(failed.item().and_then(|item| self.record(item))),
                ),
                _ => Err(Box::new(error)),
            },
        }
    }

    async fn get(&self, key: &str) -> Result<Option<DataRecord>, StoreError> {
        let output = self
            .client
            .get_item()
            .table_name(&self.table)
            .set_key(Some(self.key(key)))
            .consistent_read(true)
            .send()
            .await
            .map_err(Box::new)?;
        Ok(output.item().and_then(|item| self.record(item)))
    }

    async fn update(&self, record: &DataRecord) -> Result<(), StoreError> {
        self.client
            .put_item()
            .table_name(&self.table)
            .set_item(Some(self.item(record)))
            .send()
            .await
            .map_err(Box::new)?;
        Ok(())
    }

    async fn delete(&self, key: &str) -> Result<(), StoreError> {
        self.client
            .delete_item()
            .table_name(&self.table)
            .set_key(Some(self.key(key)))
            .send()
            .await
            .map_err(Box::new)?;
        Ok(())
    }
}
