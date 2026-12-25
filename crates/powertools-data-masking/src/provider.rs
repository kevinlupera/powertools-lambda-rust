//! Where encryption happens. The built-in provider is the AWS Encryption SDK with KMS (feature
//! `kms`); implement [`EncryptionProvider`] for anything else.

use std::collections::BTreeMap;
use std::future::Future;

use crate::error::DataMaskingError;

/// Non-secret key-value pairs bound to a ciphertext (additional authenticated data). Decrypt
/// must receive exactly the same pairs.
pub type EncryptionContext = BTreeMap<String, String>;

/// What a provider returns from decrypt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decrypted {
    /// The original bytes.
    pub plaintext: Vec<u8>,
    /// The encryption context stored with the ciphertext.
    pub context: EncryptionContext,
}

/// Encrypts and decrypts bytes. [`crate::DataMasking`] handles JSON, base64 and the context
/// check around it.
pub trait EncryptionProvider: Send + Sync + 'static {
    /// Encrypts `plaintext`, binding `context` to it.
    fn encrypt(
        &self,
        plaintext: Vec<u8>,
        context: &EncryptionContext,
    ) -> impl Future<Output = Result<Vec<u8>, DataMaskingError>> + Send;

    /// Decrypts `ciphertext`, returning the plaintext and the context stored with it.
    fn decrypt(
        &self,
        ciphertext: Vec<u8>,
    ) -> impl Future<Output = Result<Decrypted, DataMaskingError>> + Send;
}

/// The provider of a [`crate::DataMasking`] that only erases. It has no encrypt or decrypt.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoEncryption;
