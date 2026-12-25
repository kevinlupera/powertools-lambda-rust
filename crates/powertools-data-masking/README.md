# powertools-data-masking

Erase and encrypt sensitive fields in AWS Lambda functions written in Rust, like Powertools data masking.

> This is an independent community project. It is not maintained or endorsed by AWS, and it is not part of the official Powertools for AWS Lambda projects.

Use it through the umbrella crate, with the `data-masking` feature (`data-masking-kms` with the AWS service):

```toml
[dependencies]
powertools-lambda = { version = "0.1", features = ["data-masking-kms"] }
```

It is then `powertools_lambda::data_masking`. You can also depend on `powertools-data-masking` alone.

- Guide and examples: [README](https://github.com/kevinlupera/powertools-lambda-rust#data-masking)
- API: [docs.rs](https://docs.rs/powertools-data-masking)

License: MIT-0.
