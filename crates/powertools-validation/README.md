# powertools-validation

JSON Schema validation of AWS Lambda events and responses in Rust, with Powertools envelopes.

> This is an independent community project. It is not maintained or endorsed by AWS, and it is not part of the official Powertools for AWS Lambda projects.

Use it through the umbrella crate, with the `validation` feature:

```toml
[dependencies]
powertools-lambda = { version = "0.1", features = ["validation"] }
```

It is then `powertools_lambda::validation`. You can also depend on `powertools-validation` alone.

- Guide and examples: [README](https://github.com/kevinlupera/powertools-lambda-rust#validation)
- API: [docs.rs](https://docs.rs/powertools-validation)

License: MIT-0.
