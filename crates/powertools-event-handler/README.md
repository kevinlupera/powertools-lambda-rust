# powertools-event-handler

REST routing for AWS Lambda in Rust behind API Gateway, ALB and Function URLs, compatible with the Powertools for AWS Lambda event handler.

> This is an independent community project. It is not maintained or endorsed by AWS, and it is not part of the official Powertools for AWS Lambda projects.

Use it through the umbrella crate, with the `event-handler` feature:

```toml
[dependencies]
powertools-lambda = { version = "0.1", features = ["event-handler"] }
```

It is then `powertools_lambda::event_handler`. You can also depend on `powertools-event-handler` alone.

- Guide and examples: [README](https://github.com/kevinlupera/powertools-lambda-rust#event-handler)
- API: [docs.rs](https://docs.rs/powertools-event-handler)

License: MIT-0.
