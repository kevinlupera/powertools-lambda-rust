# powertools-feature-flags

Rule-based feature flags for AWS Lambda in Rust from AppConfig, compatible with the Powertools for AWS Lambda feature flags schema.

> This is an independent community project. It is not maintained or endorsed by AWS, and it is not part of the official Powertools for AWS Lambda projects.

Use it through the umbrella crate, with the `feature-flags` feature (`feature-flags-appconfig` with the AWS service):

```toml
[dependencies]
powertools-lambda = { version = "0.1", features = ["feature-flags-appconfig"] }
```

It is then `powertools_lambda::feature_flags`. You can also depend on `powertools-feature-flags` alone.

- Guide and examples: [README](https://github.com/kevinlupera/powertools-lambda-rust#feature-flags)
- API: [docs.rs](https://docs.rs/powertools-feature-flags)

License: MIT-0.
