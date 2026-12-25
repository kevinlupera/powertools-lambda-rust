# powertools-streaming

Read large S3 objects in AWS Lambda functions written in Rust without loading them into memory, like Powertools streaming.

> This is an independent community project. It is not maintained or endorsed by AWS, and it is not part of the official Powertools for AWS Lambda projects.

Use it through the umbrella crate, with the `streaming` feature (`streaming-s3` with the AWS service):

```toml
[dependencies]
powertools-lambda = { version = "0.1", features = ["streaming-s3"] }
```

It is then `powertools_lambda::streaming`. You can also depend on `powertools-streaming` alone.

- Guide and examples: [README](https://github.com/kevinlupera/powertools-lambda-rust#streaming)
- API: [docs.rs](https://docs.rs/powertools-streaming)

License: MIT-0.
