# powertools-logger

Structured JSON logger for AWS Lambda in Rust, compatible with the Powertools for AWS Lambda log format.

> This is an independent community project. It is not maintained or endorsed by AWS, and it is not part of the official Powertools for AWS Lambda projects.

Use it through the umbrella crate, with the `logger` feature:

```toml
[dependencies]
powertools-lambda = { version = "0.1", features = ["logger"] }
```

It is then `powertools_lambda::logger`. You can also depend on `powertools-logger` alone.

- Guide and examples: [README](https://github.com/kevinlupera/powertools-lambda-rust#logger)
- API: [docs.rs](https://docs.rs/powertools-logger)

License: MIT-0.
