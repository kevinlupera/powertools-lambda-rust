//! Example Lambda function that protects customer records with Powertools data masking:
//!
//! - `{"action": "protect", "tenant_id": "...", "customer": {...}}` logs a masked copy (email
//!   kept as `a****@example.com`, card numbers as `**** **** **** ****`, the password erased)
//!   and, when `KMS_KEY_ARN` is set, returns the whole record encrypted with KMS.
//! - `{"action": "reveal", "tenant_id": "...", "encrypted": "..."}` decrypts it again; the
//!   tenant id is the encryption context, so another tenant's id cannot decrypt it.
//!
//! The ciphertext is an AWS Encryption SDK message, so Powertools for Python can decrypt it
//! too. Run it locally (masking only) with `scripts/run-example.sh customers-masking`.

use lambda_runtime::{Error, LambdaEvent, tower::ServiceBuilder};
use powertools_lambda::PowertoolsLayer;
use powertools_lambda::data_masking::{
    AwsEncryptionSdkProvider, DataMasking, Mask, MaskingRules, NoEncryption,
};
use powertools_lambda::logger::Logger;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "lowercase")]
enum Request {
    Protect {
        tenant_id: String,
        customer: Value,
    },
    Reveal {
        tenant_id: String,
        encrypted: String,
    },
}

#[derive(Clone)]
struct App {
    eraser: DataMasking<NoEncryption>,
    rules: MaskingRules,
    encryption: Option<DataMasking<AwsEncryptionSdkProvider>>,
}

fn rules() -> Result<MaskingRules, Error> {
    Ok(MaskingRules::new()
        .rule("email", Mask::regex("(.)(.*)(@.*)", r"\1****\3")?)?
        .rule("cards[*].number", Mask::dynamic())?
        .rule("address.street", Mask::custom("***"))?
        .rule("$..password", Mask::default())?)
}

async fn handle(app: App, event: LambdaEvent<Request>) -> Result<Value, Error> {
    match event.payload {
        Request::Protect {
            tenant_id,
            customer,
        } => {
            let masked = app.eraser.erase_rules(&customer, &app.rules)?;
            tracing::info!(customer = %masked, %tenant_id, "customer received");
            let encrypted = match &app.encryption {
                Some(encryption) => Some(
                    encryption
                        .encrypt(&customer, &[("tenant_id", tenant_id.as_str())])
                        .await?,
                ),
                None => None,
            };
            Ok(json!({"masked": masked, "encrypted": encrypted}))
        }
        Request::Reveal {
            tenant_id,
            encrypted,
        } => {
            let masker = app
                .encryption
                .as_ref()
                .ok_or("KMS_KEY_ARN is not set, so nothing can be decrypted")?;
            let customer = masker
                .decrypt(&encrypted, &[("tenant_id", tenant_id.as_str())])
                .await?;
            tracing::info!(%tenant_id, "customer decrypted");
            Ok(json!({"customer": customer}))
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    Logger::from_env().init()?;
    // One or more key ARNs, separated by commas.
    let encryption = if let Ok(keys) = std::env::var("KMS_KEY_ARN") {
        let keys = keys.split(',').map(str::trim).filter(|k| !k.is_empty());
        Some(DataMasking::new().with_provider(AwsEncryptionSdkProvider::new(keys).await?))
    } else {
        tracing::warn!("KMS_KEY_ARN not set: customers are masked but not encrypted");
        None
    };
    let app = App {
        // Not every customer has cards or a backup password: skip rules that match nothing.
        eraser: DataMasking::new().raise_on_missing_field(false),
        rules: rules()?,
        encryption,
    };
    let service = ServiceBuilder::new()
        .layer(PowertoolsLayer::new())
        .service_fn(move |event| handle(app.clone(), event));
    lambda_runtime::run(service).await
}
