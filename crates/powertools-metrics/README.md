# powertools-metrics

CloudWatch custom metrics for AWS Lambda in Rust through the Embedded Metric Format, compatible with Powertools for AWS Lambda.

> This is an independent community project. It is not maintained or endorsed by AWS, and it is not part of the official Powertools for AWS Lambda projects.

Use it through the umbrella crate, with the `metrics` feature:

```toml
[dependencies]
powertools-lambda = { version = "0.1", features = ["metrics"] }
```

It is then `powertools_lambda::metrics`. You can also depend on `powertools-metrics` alone.

- Guide and examples: [README](https://github.com/kevinlupera/powertools-lambda-rust#metrics)
- API: [docs.rs](https://docs.rs/powertools-metrics)

License: MIT-0.
