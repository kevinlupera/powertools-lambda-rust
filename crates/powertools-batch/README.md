# powertools-batch

Partial batch responses for SQS, Kinesis and DynamoDB Streams in AWS Lambda functions in Rust, compatible with Powertools for AWS Lambda.

> This is an independent community project. It is not maintained or endorsed by AWS, and it is not part of the official Powertools for AWS Lambda projects.

Use it through the umbrella crate, with the `batch` feature:

```toml
[dependencies]
powertools-lambda = { version = "0.1", features = ["batch"] }
```

It is then `powertools_lambda::batch`. You can also depend on `powertools-batch` alone.

- Guide and examples: [README](https://github.com/kevinlupera/powertools-lambda-rust#batch)
- API: [docs.rs](https://docs.rs/powertools-batch)

License: MIT-0.
