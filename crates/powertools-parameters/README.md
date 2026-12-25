# powertools-parameters

Cached parameters and secrets for AWS Lambda in Rust from SSM, Secrets Manager, AppConfig and DynamoDB, compatible with Powertools for AWS Lambda.

> This is an independent community project. It is not maintained or endorsed by AWS, and it is not part of the official Powertools for AWS Lambda projects.

Use it through the umbrella crate, with the `parameters` feature (`parameters-ssm` with the AWS service):

```toml
[dependencies]
powertools-lambda = { version = "0.1", features = ["parameters-ssm"] }
```

It is then `powertools_lambda::parameters`. You can also depend on `powertools-parameters` alone.

- Guide and examples: [README](https://github.com/kevinlupera/powertools-lambda-rust#parameters)
- API: [docs.rs](https://docs.rs/powertools-parameters)

License: MIT-0.
