# powertools-idempotency

Idempotent AWS Lambda handlers in Rust with DynamoDB, compatible with Powertools for AWS Lambda.

> This is an independent community project. It is not maintained or endorsed by AWS, and it is not part of the official Powertools for AWS Lambda projects.

Use it through the umbrella crate, with the `idempotency` feature (`idempotency-dynamodb` with the AWS service):

```toml
[dependencies]
powertools-lambda = { version = "0.1", features = ["idempotency-dynamodb"] }
```

It is then `powertools_lambda::idempotency`. You can also depend on `powertools-idempotency` alone.

- Guide and examples: [README](https://github.com/kevinlupera/powertools-lambda-rust#idempotency)
- API: [docs.rs](https://docs.rs/powertools-idempotency)

License: MIT-0.
