---
name: powertools-rust-data-masking
description: Masks or encrypts sensitive data in an AWS Lambda function written in Rust with the powertools-lambda crate, erasing fields such as emails, card numbers and passwords before logging or returning them, or encrypting whole records with AWS KMS in the AWS Encryption SDK format shared with Powertools for Python. Use when the user asks to mask, redact, erase, hide or encrypt PII or sensitive fields, to keep secrets out of logs, or to encrypt data with KMS in a Rust Lambda.
---

# Data masking in a Rust Lambda

## 1. Pick erase or encrypt

- **Erase** when nobody needs the original again: logs, analytics, responses to other teams.
  It is irreversible and needs no AWS service.
- **Encrypt** when someone must read it later: store or pass on the whole record, and decrypt
  where it is needed. It needs a symmetric KMS key ARN.

## 2. Dependencies

```toml
powertools-lambda = { version = "0.1", features = ["logger", "data-masking"] }          # erase only
powertools-lambda = { version = "0.1", features = ["logger", "data-masking-kms"] }      # and KMS
```

## 3. Erase

```rust
let masker = DataMasking::new();
let safe = masker.erase_fields(&order, &["customer.email", "payment.card", "$..password"])?;
tracing::info!(order = %safe, "order received");
```

Use `MaskingRules` when people still need to recognize the value:

| Need | Mask |
| --- | --- |
| Hide completely | `Mask::default()` → `*****` |
| Keep the shape (`1234 5678` → `**** ****`) | `Mask::dynamic()` |
| A fixed placeholder | `Mask::custom("[hidden]")` |
| Keep part (`a****@example.com`, last 4 digits) | `Mask::regex(r"(.)(.*)(@.*)", r"\1****\3")?`, `Mask::regex(r".*(\d{4})$", r"****\1")?` |

Fields: `a.b`, `list[*].x`, `list[-1]`, `..name` (any depth), `list[?(@.amount > 100)]`. A field
that matches nothing fails with `FieldNotFound`; use `.raise_on_missing_field(false)` for
optional fields. Create the masker and rules once in `main`, not per request.

## 4. Encrypt

```rust
let kms = DataMasking::new().with_provider(AwsEncryptionSdkProvider::new([key_arn]).await?);
let ciphertext = kms.encrypt(&record, &[("tenant_id", &tenant)]).await?;
let record: Record = kms.decrypt_as(&ciphertext, &[("tenant_id", &tenant)]).await?;
```

- Use key ARNs, never aliases. The role needs `kms:GenerateDataKey` and `kms:Decrypt`
  (plus `kms:Encrypt` with several keys).
- Put a non-secret value that ties the data to its owner, such as the tenant id, in the
  context. Decrypt fails with `ContextMismatch` if it differs. Never put secrets or random
  values there: KMS logs the context in CloudTrail.
- Powertools for Python can decrypt what Rust encrypts and the other way around.
- Give encrypting functions at least 512 MB; cryptography is CPU-bound.

## 5. Test

Erase is pure: assert on the returned `Value`, including that the secret text appears nowhere
in `to_string()`. For encryption, implement `EncryptionProvider` with a fake in tests, or run
against KMS in Floci (`AWS_ENDPOINT_URL=http://localhost:4566`).
