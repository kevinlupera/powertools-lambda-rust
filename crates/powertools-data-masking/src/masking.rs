use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::error::DataMaskingError;
use crate::jsonpath::{FieldPath, get_mut};
use crate::mask::Mask;
use crate::provider::{EncryptionContext, EncryptionProvider, NoEncryption};

/// The context key the AWS Encryption SDK adds for signed algorithm suites; ignored when
/// comparing contexts, as in Powertools.
const PUBLIC_KEY_CONTEXT: &str = "aws-crypto-public-key";

/// Per-field masks, applied in the order they were added, like Powertools' `masking_rules`.
#[derive(Debug, Clone, Default)]
pub struct MaskingRules {
    rules: Vec<(FieldPath, Mask)>,
}

impl MaskingRules {
    /// No rules yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Masks what `field` selects with `mask`.
    ///
    /// # Errors
    ///
    /// [`DataMaskingError::InvalidExpression`] when `field` is not a supported expression.
    pub fn rule(mut self, field: &str, mask: Mask) -> Result<Self, DataMaskingError> {
        self.rules.push((FieldPath::parse(field)?, mask));
        Ok(self)
    }
}

/// Erases, encrypts and decrypts sensitive data, with the behavior of Powertools for AWS
/// Lambda (Python).
///
/// ```
/// use powertools_data_masking::{DataMasking, Mask, MaskingRules};
/// use serde_json::json;
///
/// let masker = DataMasking::new();
/// let order = json!({"email": "ana@example.com", "card": "4111 1111 1111 1111", "total": 37.0});
///
/// let erased = masker.erase_fields(&order, &["email", "card"]).unwrap();
/// assert_eq!(erased, json!({"email": "*****", "card": "*****", "total": 37.0}));
///
/// let rules = MaskingRules::new()
///     .rule("email", Mask::regex("(.)(.*)(@.*)", r"\1****\3").unwrap()).unwrap()
///     .rule("card", Mask::dynamic()).unwrap();
/// let masked = masker.erase_rules(&order, &rules).unwrap();
/// assert_eq!(masked["email"], "a****@example.com");
/// assert_eq!(masked["card"], "**** **** **** ****");
/// ```
#[derive(Debug, Clone)]
pub struct DataMasking<P = NoEncryption> {
    provider: P,
    raise_on_missing_field: bool,
}

impl Default for DataMasking<NoEncryption> {
    fn default() -> Self {
        Self::new()
    }
}

impl DataMasking<NoEncryption> {
    /// A masker that erases. Add a provider with [`DataMasking::with_provider`] to encrypt.
    #[must_use]
    pub fn new() -> Self {
        Self {
            provider: NoEncryption,
            raise_on_missing_field: true,
        }
    }
}

fn to_json(data: &impl Serialize) -> Result<Value, DataMaskingError> {
    serde_json::to_value(data).map_err(|error| DataMaskingError::Serialization(error.to_string()))
}

impl<P> DataMasking<P> {
    /// Uses `provider` for [`DataMasking::encrypt`] and [`DataMasking::decrypt`].
    #[must_use]
    pub fn with_provider<Q: EncryptionProvider>(self, provider: Q) -> DataMasking<Q> {
        DataMasking {
            provider,
            raise_on_missing_field: self.raise_on_missing_field,
        }
    }

    /// When `false`, a field expression that matches nothing logs a warning instead of
    /// failing with [`DataMaskingError::FieldNotFound`]. Default `true`.
    #[must_use]
    pub fn raise_on_missing_field(mut self, raise: bool) -> Self {
        self.raise_on_missing_field = raise;
        self
    }

    /// The provider.
    pub fn provider(&self) -> &P {
        &self.provider
    }

    /// Erases all of `data`: `"*****"`, or a list of them for a list.
    ///
    /// # Errors
    ///
    /// [`DataMaskingError::Serialization`] when `data` cannot be turned into JSON.
    pub fn erase(&self, data: &impl Serialize) -> Result<Value, DataMaskingError> {
        Ok(Mask::default().apply(&to_json(data)?))
    }

    /// Erases all of `data` with `mask`.
    ///
    /// # Errors
    ///
    /// [`DataMaskingError::Serialization`] when `data` cannot be turned into JSON.
    pub fn erase_with(
        &self,
        data: &impl Serialize,
        mask: &Mask,
    ) -> Result<Value, DataMaskingError> {
        Ok(mask.apply(&to_json(data)?))
    }

    /// Erases what each expression in `fields` selects, such as `"email"`,
    /// `"address.street"`, `"items[*].card"` or `"$..password"`.
    ///
    /// # Errors
    ///
    /// [`DataMaskingError::FieldNotFound`] when an expression matches nothing (unless
    /// [`DataMasking::raise_on_missing_field`] is off), an invalid expression, or data that is
    /// not an object or list.
    pub fn erase_fields<S: AsRef<str>>(
        &self,
        data: &impl Serialize,
        fields: &[S],
    ) -> Result<Value, DataMaskingError> {
        self.erase_fields_with(data, fields, &Mask::default())
    }

    /// Like [`DataMasking::erase_fields`], with `mask` for every field.
    ///
    /// # Errors
    ///
    /// As [`DataMasking::erase_fields`].
    pub fn erase_fields_with<S: AsRef<str>>(
        &self,
        data: &impl Serialize,
        fields: &[S],
        mask: &Mask,
    ) -> Result<Value, DataMaskingError> {
        let mut data = traversable(to_json(data)?)?;
        for field in fields {
            let path = FieldPath::parse(field.as_ref())?;
            self.mask_path(&mut data, &path, mask, false)?;
        }
        Ok(data)
    }

    /// Masks each field with its own rule. Fields whose value is `null` are left as they are.
    ///
    /// # Errors
    ///
    /// As [`DataMasking::erase_fields`].
    pub fn erase_rules(
        &self,
        data: &impl Serialize,
        rules: &MaskingRules,
    ) -> Result<Value, DataMaskingError> {
        let mut data = traversable(to_json(data)?)?;
        for (path, mask) in &rules.rules {
            self.mask_path(&mut data, path, mask, true)?;
        }
        Ok(data)
    }

    fn mask_path(
        &self,
        data: &mut Value,
        path: &FieldPath,
        mask: &Mask,
        skip_null: bool,
    ) -> Result<(), DataMaskingError> {
        let locations = path.find(data);
        if locations.is_empty() {
            if self.raise_on_missing_field {
                return Err(DataMaskingError::FieldNotFound {
                    expression: path.to_string(),
                });
            }
            tracing::warn!(expression = %path, "field or expression not found; nothing masked");
            return Ok(());
        }
        for location in locations {
            if let Some(value) = get_mut(data, &location)
                && !(skip_null && value.is_null())
            {
                *value = mask.apply(value);
            }
        }
        Ok(())
    }
}

fn traversable(data: Value) -> Result<Value, DataMaskingError> {
    match data {
        Value::Object(_) | Value::Array(_) => Ok(data),
        Value::Null => Err(DataMaskingError::UnsupportedType("null".into())),
        Value::Bool(_) => Err(DataMaskingError::UnsupportedType("a boolean".into())),
        Value::Number(_) => Err(DataMaskingError::UnsupportedType("a number".into())),
        Value::String(_) => Err(DataMaskingError::UnsupportedType(
            "a string (parse JSON text with serde_json::from_str first)".into(),
        )),
    }
}

fn context_of(pairs: &[(&str, &str)]) -> EncryptionContext {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

impl<P: EncryptionProvider> DataMasking<P> {
    /// Encrypts all of `data` as JSON and returns the ciphertext in base64. With the `kms`
    /// provider, the result is an AWS Encryption SDK message that Powertools for Python,
    /// TypeScript, Java and .NET can decrypt.
    ///
    /// `context` pairs are bound to the ciphertext and must be given again to decrypt. They
    /// are not secret: KMS logs them in CloudTrail.
    ///
    /// # Errors
    ///
    /// [`DataMaskingError::Serialization`], or the provider's error, such as
    /// [`DataMaskingError::EncryptKey`].
    pub async fn encrypt(
        &self,
        data: &impl Serialize,
        context: &[(&str, &str)],
    ) -> Result<String, DataMaskingError> {
        let plaintext = serde_json::to_vec(data)
            .map_err(|error| DataMaskingError::Serialization(error.to_string()))?;
        let ciphertext = self
            .provider
            .encrypt(plaintext, &context_of(context))
            .await?;
        Ok(STANDARD.encode(ciphertext))
    }

    /// Decrypts what [`DataMasking::encrypt`] returned, with the same `context`.
    ///
    /// # Errors
    ///
    /// [`DataMaskingError::DecryptValue`] for text that is not a ciphertext,
    /// [`DataMaskingError::ContextMismatch`] when `context` differs from the one used to
    /// encrypt, or the provider's error, such as [`DataMaskingError::DecryptKey`].
    pub async fn decrypt(
        &self,
        ciphertext: &str,
        context: &[(&str, &str)],
    ) -> Result<Value, DataMaskingError> {
        self.decrypt_as(ciphertext, context).await
    }

    /// Like [`DataMasking::decrypt`], reading the result as `T`.
    ///
    /// # Errors
    ///
    /// As [`DataMasking::decrypt`], or [`DataMaskingError::Serialization`] when the data is
    /// not a `T`.
    pub async fn decrypt_as<T: DeserializeOwned>(
        &self,
        ciphertext: &str,
        context: &[(&str, &str)],
    ) -> Result<T, DataMaskingError> {
        let bytes = STANDARD
            .decode(ciphertext.trim())
            .map_err(|error| DataMaskingError::DecryptValue(error.to_string()))?;
        let mut decrypted = self.provider.decrypt(bytes).await?;
        decrypted.context.remove(PUBLIC_KEY_CONTEXT);
        if decrypted.context != context_of(context) {
            return Err(DataMaskingError::ContextMismatch);
        }
        serde_json::from_slice(&decrypted.plaintext)
            .map_err(|error| DataMaskingError::Serialization(error.to_string()))
    }
}
