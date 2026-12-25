# powertools-tracer

AWS X-Ray tracing for AWS Lambda in Rust from tracing spans, compatible with the Powertools for AWS Lambda tracer.

> This is an independent community project. It is not maintained or endorsed by AWS, and it is not part of the official Powertools for AWS Lambda projects.

Use it through the umbrella crate, with the `tracer` feature:

```toml
[dependencies]
powertools-lambda = { version = "0.1", features = ["tracer"] }
```

It is then `powertools_lambda::tracer`. You can also depend on `powertools-tracer` alone.

- Guide and examples: [README](https://github.com/kevinlupera/powertools-lambda-rust#tracer)
- API: [docs.rs](https://docs.rs/powertools-tracer)

License: MIT-0.
