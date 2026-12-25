//! Encryption with the AWS Encryption SDK and AWS KMS, as Powertools'
//! `AWSEncryptionSDKProvider`.

use std::fmt;
use std::sync::Arc;

use aws_esdk::client as esdk_client;
use aws_esdk::material_providers::client as mpl_client;
use aws_esdk::material_providers::types::keyring::KeyringRef;
use aws_esdk::material_providers::types::material_providers_config::MaterialProvidersConfig;
use aws_esdk::types::aws_encryption_sdk_config::AwsEncryptionSdkConfig;
use aws_smithy_types::Blob;

use crate::error::DataMaskingError;
use crate::provider::{Decrypted, EncryptionContext, EncryptionProvider};

/// Envelope encryption with one or more KMS keys, in the AWS Encryption SDK message format,
/// with the SDK's default algorithm suite (`AES_256_GCM_HKDF_SHA512_COMMIT_KEY_ECDSA_P384`)
/// and commitment policy. Ciphertexts are interchangeable with Powertools for Python,
/// TypeScript, Java and .NET.
///
/// Give key ARNs, not aliases or key ids. With several keys, the data key is encrypted under
/// each, and decrypt succeeds with any of them. The role needs `kms:GenerateDataKey`,
/// `kms:Encrypt` (for the second and later keys) and `kms:Decrypt`.
///
/// Unlike Python, data keys are not cached: each encrypt calls `GenerateDataKey`.
#[derive(Clone)]
pub struct AwsEncryptionSdkProvider {
    client: Arc<esdk_client::Client>,
    keyring: KeyringRef,
    keys: Vec<String>,
}

impl fmt::Debug for AwsEncryptionSdkProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AwsEncryptionSdkProvider")
            .field("keys", &self.keys)
            .finish_non_exhaustive()
    }
}

fn setup_error(error: impl fmt::Debug) -> DataMaskingError {
    DataMaskingError::EncryptKey(format!(
        "could not set up the AWS Encryption SDK: {error:?}"
    ))
}

/// The region in a KMS key ARN: `arn:aws:kms:us-east-1:111122223333:key/...`.
fn region_of(key: &str) -> Option<String> {
    let parts: Vec<&str> = key.split(':').collect();
    (parts.len() >= 6 && parts[0] == "arn" && parts[2] == "kms" && !parts[3].is_empty())
        .then(|| parts[3].to_string())
}

impl AwsEncryptionSdkProvider {
    /// A provider for `keys`, with the AWS configuration from the environment.
    ///
    /// # Errors
    ///
    /// [`DataMaskingError::EncryptKey`] when no key is given or the SDK cannot be set up.
    pub async fn new<I, K>(keys: I) -> Result<Self, DataMaskingError>
    where
        I: IntoIterator<Item = K>,
        K: Into<String>,
    {
        let config = aws_config::load_defaults(aws_config::BehaviorVersion::latest()).await;
        Self::from_conf(&config, keys).await
    }

    /// A provider for `keys` with `config`, for a custom endpoint or credentials. Each key gets
    /// a KMS client in the region of its ARN.
    ///
    /// # Errors
    ///
    /// As [`AwsEncryptionSdkProvider::new`].
    pub async fn from_conf<I, K>(
        config: &aws_config::SdkConfig,
        keys: I,
    ) -> Result<Self, DataMaskingError>
    where
        I: IntoIterator<Item = K>,
        K: Into<String>,
    {
        let keys: Vec<String> = keys.into_iter().map(Into::into).collect();
        if keys.is_empty() {
            return Err(DataMaskingError::EncryptKey(
                "give at least one KMS key ARN".into(),
            ));
        }
        let mpl = mpl_client::Client::from_conf(
            MaterialProvidersConfig::builder()
                .build()
                .map_err(setup_error)?,
        )
        .map_err(setup_error)?;
        let mut keyrings = Vec::with_capacity(keys.len());
        for key in &keys {
            let mut kms = aws_sdk_kms::config::Builder::from(config);
            if let Some(region) = region_of(key) {
                kms = kms.region(aws_sdk_kms::config::Region::new(region));
            }
            let keyring = mpl
                .create_aws_kms_keyring()
                .kms_key_id(key.clone())
                .kms_client(aws_sdk_kms::Client::from_conf(kms.build()))
                .send()
                .await
                .map_err(setup_error)?;
            keyrings.push(keyring);
        }
        let mut keyrings = keyrings.into_iter();
        let Some(generator) = keyrings.next() else {
            return Err(setup_error("no keyring"));
        };
        let children: Vec<KeyringRef> = keyrings.collect();
        let keyring = if children.is_empty() {
            generator
        } else {
            mpl.create_multi_keyring()
                .generator(generator)
                .child_keyrings(children)
                .send()
                .await
                .map_err(setup_error)?
        };
        let client = esdk_client::Client::from_conf(
            AwsEncryptionSdkConfig::builder()
                .build()
                .map_err(setup_error)?,
        )
        .map_err(setup_error)?;
        Ok(Self {
            client: Arc::new(client),
            keyring,
            keys,
        })
    }

    /// The key ARNs.
    #[must_use]
    pub fn keys(&self) -> &[String] {
        &self.keys
    }
}

fn mentions_keys(error: &impl fmt::Debug) -> bool {
    let text = format!("{error:?}");
    text.contains("Kms") || text.contains("KMS") || text.contains("kms")
}

impl EncryptionProvider for AwsEncryptionSdkProvider {
    async fn encrypt(
        &self,
        plaintext: Vec<u8>,
        context: &EncryptionContext,
    ) -> Result<Vec<u8>, DataMaskingError> {
        let output = self
            .client
            .encrypt()
            .plaintext(plaintext)
            .keyring(self.keyring.clone())
            .encryption_context(
                context
                    .clone()
                    .into_iter()
                    .collect::<std::collections::HashMap<_, _>>(),
            )
            .send()
            .await
            .map_err(|error| DataMaskingError::EncryptKey(format!("{error:?}")))?;
        output
            .ciphertext
            .map(Blob::into_inner)
            .ok_or_else(|| DataMaskingError::EncryptKey("no ciphertext returned".into()))
    }

    async fn decrypt(&self, ciphertext: Vec<u8>) -> Result<Decrypted, DataMaskingError> {
        let output = self
            .client
            .decrypt()
            .ciphertext(ciphertext)
            .keyring(self.keyring.clone())
            .send()
            .await
            .map_err(|error| {
                if mentions_keys(&error) {
                    DataMaskingError::DecryptKey(format!("{error:?}"))
                } else {
                    DataMaskingError::DecryptValue(format!("{error:?}"))
                }
            })?;
        let plaintext = output
            .plaintext
            .map(Blob::into_inner)
            .ok_or_else(|| DataMaskingError::DecryptValue("no plaintext returned".into()))?;
        let context = output
            .encryption_context
            .unwrap_or_default()
            .into_iter()
            .collect();
        Ok(Decrypted { plaintext, context })
    }
}

#[cfg(test)]
mod tests {
    use super::region_of;

    #[test]
    fn reads_the_region_of_a_key_arn() {
        assert_eq!(
            region_of("arn:aws:kms:sa-east-1:111122223333:key/abcd").as_deref(),
            Some("sa-east-1")
        );
        assert_eq!(region_of("alias/my-key"), None);
    }
}
