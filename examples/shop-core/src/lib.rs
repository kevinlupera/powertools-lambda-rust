//! Shared code of the shop example: the order model, the bundled schemas and flags, and where
//! orders are kept.
//!
//! With `ORDERS_TABLE` and `ORDERS_QUEUE_URL` (or the SSM parameters that hold them), orders go
//! to DynamoDB and SQS. Without them, everything stays in memory, so the functions also run
//! with `scripts/run-example.sh`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use aws_sdk_dynamodb::types::AttributeValue;
use lambda_runtime::Error;
use serde::{Deserialize, Serialize};

mod setup;
pub use setup::{ConfigStore, RecordStore, Shop};

/// JSON Schema of the `POST /orders` body.
pub const ORDER_REQUEST_SCHEMA: &str = include_str!("../config/order_request.schema.json");
/// JSON Schema of the message the API puts on the queue.
pub const ORDER_MESSAGE_SCHEMA: &str = include_str!("../config/order_message.schema.json");
/// Feature flags used when AppConfig is not configured.
pub const BUNDLED_FEATURES: &str = include_str!("../config/features.json");

/// One line of an order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// Product code.
    pub sku: String,
    /// How many.
    pub quantity: u32,
    /// Price of one.
    pub unit_price: f64,
}

/// The `POST /orders` body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewOrder {
    /// Chosen by the client and sent again on retries.
    pub client_token: String,
    /// Who buys.
    pub customer_id: String,
    /// Two-letter country code.
    #[serde(default)]
    pub country: Option<String>,
    /// `free` or `premium`.
    #[serde(default)]
    pub tier: Option<String>,
    /// What they buy.
    pub items: Vec<Item>,
}

/// A stored order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Order {
    /// Order id.
    pub order_id: String,
    /// Who buys.
    pub customer_id: String,
    /// What they buy.
    pub items: Vec<Item>,
    /// Sum of the items.
    pub subtotal: f64,
    /// Shipping discount applied, in percent.
    pub shipping_discount_percent: u32,
    /// What they pay.
    pub total: f64,
    /// `PLACED`, then `CONFIRMED` by the worker.
    pub status: String,
}

/// The message the API sends to the worker.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OrderPlaced {
    /// Order id.
    pub order_id: String,
    /// Who buys.
    pub customer_id: String,
    /// What they pay.
    pub total: f64,
}

/// Where orders and messages go.
#[derive(Clone, Debug)]
pub enum Backend {
    /// DynamoDB table and SQS queue.
    Aws {
        /// DynamoDB client.
        dynamodb: aws_sdk_dynamodb::Client,
        /// SQS client.
        sqs: aws_sdk_sqs::Client,
        /// Orders table name.
        table: String,
        /// Queue URL.
        queue_url: String,
    },
    /// In process memory, for local runs.
    Memory(Arc<Mutex<HashMap<String, Order>>>),
}

impl Backend {
    /// The AWS backend for `table` and `queue_url`.
    pub async fn aws(table: String, queue_url: String) -> Self {
        let config = aws_config::load_defaults(aws_config::BehaviorVersion::latest()).await;
        Self::Aws {
            dynamodb: aws_sdk_dynamodb::Client::new(&config),
            sqs: aws_sdk_sqs::Client::new(&config),
            table,
            queue_url,
        }
    }

    /// The in-memory backend.
    #[must_use]
    pub fn memory() -> Self {
        Self::Memory(Arc::default())
    }

    /// Saves `order`.
    ///
    /// # Errors
    ///
    /// When DynamoDB fails.
    pub async fn save(&self, order: &Order) -> Result<(), Error> {
        match self {
            Self::Aws {
                dynamodb, table, ..
            } => {
                dynamodb
                    .put_item()
                    .table_name(table)
                    .item("order_id", AttributeValue::S(order.order_id.clone()))
                    .item("status", AttributeValue::S(order.status.clone()))
                    .item("document", AttributeValue::S(serde_json::to_string(order)?))
                    .send()
                    .await?;
            }
            Self::Memory(orders) => {
                orders
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(order.order_id.clone(), order.clone());
            }
        }
        Ok(())
    }

    /// Reads an order.
    ///
    /// # Errors
    ///
    /// When DynamoDB fails or the stored document is not an order.
    pub async fn load(&self, order_id: &str) -> Result<Option<Order>, Error> {
        match self {
            Self::Aws {
                dynamodb, table, ..
            } => {
                let item = dynamodb
                    .get_item()
                    .table_name(table)
                    .key("order_id", AttributeValue::S(order_id.to_string()))
                    .consistent_read(true)
                    .send()
                    .await?
                    .item;
                let Some(item) = item else { return Ok(None) };
                let document = item
                    .get("document")
                    .and_then(|v| v.as_s().ok())
                    .ok_or("order without document")?;
                let mut order: Order = serde_json::from_str(document)?;
                if let Some(status) = item.get("status").and_then(|v| v.as_s().ok()) {
                    order.status.clone_from(status);
                }
                Ok(Some(order))
            }
            Self::Memory(orders) => Ok(orders
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(order_id)
                .cloned()),
        }
    }

    /// Marks an order as confirmed.
    ///
    /// # Errors
    ///
    /// When DynamoDB fails.
    pub async fn confirm(&self, order_id: &str) -> Result<(), Error> {
        match self {
            Self::Aws {
                dynamodb, table, ..
            } => {
                dynamodb
                    .update_item()
                    .table_name(table)
                    .key("order_id", AttributeValue::S(order_id.to_string()))
                    .update_expression("SET #status = :confirmed")
                    .expression_attribute_names("#status", "status")
                    .expression_attribute_values(
                        ":confirmed",
                        AttributeValue::S("CONFIRMED".into()),
                    )
                    .send()
                    .await?;
            }
            Self::Memory(orders) => {
                if let Some(order) = orders
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .get_mut(order_id)
                {
                    order.status = "CONFIRMED".into();
                }
            }
        }
        Ok(())
    }

    /// Tells the worker about a new order.
    ///
    /// # Errors
    ///
    /// When SQS fails.
    pub async fn publish(&self, message: &OrderPlaced) -> Result<(), Error> {
        match self {
            Self::Aws { sqs, queue_url, .. } => {
                sqs.send_message()
                    .queue_url(queue_url)
                    .message_body(serde_json::to_string(message)?)
                    .send()
                    .await?;
            }
            Self::Memory(_) => {
                tracing::info!(order_id = %message.order_id, "order queued (in memory)");
            }
        }
        Ok(())
    }
}

/// The numeric part of a customer id, for percentage rollouts: `c-1205` is 1205.
#[must_use]
pub fn customer_number(customer_id: &str) -> u64 {
    customer_id
        .trim_start_matches(|c: char| !c.is_ascii_digit())
        .parse()
        .unwrap_or(0)
}
