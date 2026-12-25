//! Data masking for AWS Lambda functions written in Rust, with the behavior of Powertools for
//! AWS Lambda (Python).
//!
//! - [`DataMasking::erase_fields`] irreversibly replaces fields with `"*****"`; pick fields with
//!   a JSONPath subset (`email`, `address.street`, `items[*].card`, `$..password`,
//!   `orders[?(@.total > 100)]`).
//! - [`MaskingRules`] give each field its own [`Mask`]: keep the length, a fixed text, or a
//!   regular expression that keeps part of the value (`j****@example.com`).
//! - [`DataMasking::encrypt`] and [`DataMasking::decrypt`] protect a whole payload with an
//!   [`EncryptionProvider`]; with feature `kms`, `AwsEncryptionSdkProvider` writes AWS
//!   Encryption SDK messages that Powertools for Python and other languages can decrypt.
//!
//! ```
//! use powertools_data_masking::DataMasking;
//! use serde_json::json;
//!
//! let customer = json!({"name": "Ana", "address": {"street": "Av. 9 de Octubre", "city": "Guayaquil"}});
//! let erased = DataMasking::new().erase_fields(&customer, &["address.street"]).unwrap();
//! assert_eq!(erased, json!({"name": "Ana", "address": {"street": "*****", "city": "Guayaquil"}}));
//! ```
#![cfg_attr(docsrs, feature(doc_cfg))]

mod error;
mod jsonpath;
#[cfg(feature = "kms")]
mod kms;
mod mask;
mod masking;
mod provider;

pub use error::DataMaskingError;
pub use jsonpath::FieldPath;
#[cfg(feature = "kms")]
pub use kms::AwsEncryptionSdkProvider;
pub use mask::{DATA_MASKING_STRING, Mask};
pub use masking::{DataMasking, MaskingRules};
pub use provider::{Decrypted, EncryptionContext, EncryptionProvider, NoEncryption};
