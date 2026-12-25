# powertools-lambda

Community Powertools for AWS Lambda in Rust: logging, metrics, tracing, idempotency, event handler, parameters, batch, validation, feature flags, data masking and streaming.

> This is an independent community project. It is not maintained or endorsed by AWS, and it is not part of the official Powertools for AWS Lambda projects.

Turn on the utilities you need; each is a cargo feature and a module:

```toml
[dependencies]
powertools-lambda = { version = "0.1", features = ["logger", "metrics", "tracer"] }
```

Features: `logger` (default), `metrics`, `tracer`, `idempotency` (`idempotency-dynamodb`),
`event-handler`, `parameters` (`parameters-ssm`, `parameters-secrets`, `parameters-appconfig`,
`parameters-dynamodb`), `batch`, `validation`, `feature-flags` (`feature-flags-appconfig`),
`data-masking` (`data-masking-kms`) and `streaming` (`streaming-s3`).

- Guide and examples: [README](https://github.com/kevinlupera/powertools-lambda-rust#readme)
- API: [docs.rs](https://docs.rs/powertools-lambda)
- Changelog: [CHANGELOG.md](https://github.com/kevinlupera/powertools-lambda-rust/blob/main/crates/powertools-lambda/CHANGELOG.md)

License: MIT-0.
