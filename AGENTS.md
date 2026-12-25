# AGENTS.md

Guide for coding agents (Claude Code, Codex, Cursor, Gemini CLI, Copilot, and others)
working in this repository. Humans can read it too: it is the short version of how the
project works.

## Read also

[CONTRIBUTING.md](CONTRIBUTING.md) for the contribution rules that apply to people and agents alike.

## What this project is

A community toolkit for AWS Lambda functions written in Rust, inspired by Powertools for AWS
Lambda. It is not an AWS project. Today it ships a structured JSON logger, metrics (EMF), an
AWS X-Ray tracer, idempotency with DynamoDB, a REST event handler, cached parameters, batch
processing with partial failures, JSON Schema validation, feature flags, data masking and streaming.

The north star: a Rust Lambda that uses this crate produces the same log keys, environment
variables and behavior as a Python or TypeScript Lambda that uses Powertools, through APIs
that feel native in Rust (`tracing`, tower layers, `Drop`), not ported decorators.

## Map

| Path | What it holds |
| --- | --- |
| `crates/powertools-common` | `ServiceConfig`, `ColdStart`, `PowertoolsLayer` (tower layer that opens the `powertools` span per invocation), X-Ray header parsing, `KeyPath` (the JMESPath subset shared by idempotency and validation) |
| `crates/powertools-logger` | `PowertoolsJsonLayer` (tracing-subscriber layer that writes JSON lines), `Logger` builder, level parsing |
| `crates/powertools-metrics` | `Metrics` (EMF buffer, flushed by `PowertoolsLayer` through `InvocationHook`), `Unit`, `Resolution`, limits |
| `crates/powertools-tracer` | `Tracer` (hook that reads the trace header and records errors), `XRayLayer` (tracing-subscriber layer that turns spans into X-Ray subsegments), UDP emitter |
| `crates/powertools-idempotency` | `Idempotency` (key hashing, lock, replay), `IdempotencyLayer`, `PersistenceStore` with `MemoryStore` and `DynamoDbStore` (feature `dynamodb`), JMESPath subset, Python-compatible JSON |
| `crates/powertools-event-handler` | `Router` (a `Service<lambda_http::Request>`), `RouteRequest`, `IntoResponse`, `ServiceError`, `CorsConfig` |
| `crates/powertools-parameters` | `Provider` (cache, JSON), `ParameterStore` with `MemoryStore` and the AWS sources (features `ssm`, `secrets`, `appconfig`, `dynamodb`) |
| `crates/powertools-batch` | `BatchProcessor`, `SqsFifoProcessor`, SQS, Kinesis and DynamoDB Streams record types, `BatchResponse` |
| `crates/powertools-validation` | `Schema` (compiled JSON Schema), `Validator` (schema plus envelope), `ValidationLayer`, `envelopes` |
| `crates/powertools-streaming` | `SeekableStream` (ranged reads with seek), `S3Object` (feature `s3`), `ReadTransforms` (gzip, lines, CSV), `ZipArchive` |
| `crates/powertools-data-masking` | `FieldPath` (JSONPath subset), `Mask` (erase rules), `DataMasking` (erase, encrypt, decrypt, context check), `AwsEncryptionSdkProvider` (feature `kms`) |
| `crates/powertools-feature-flags` | `Features` (schema check), `evaluate_feature` (rules and the 19 actions), `FeatureFlags` (store, cache, envelope) |
| `crates/powertools-lambda` | Umbrella crate. One cargo feature per utility. Users depend on this one |
| `examples/hello-logger`, `examples/orders-metrics`, `examples/payments-tracer`, `examples/orders-idempotency`, `examples/todos-api`, `examples/config-parameters`, `examples/orders-batch`, `examples/orders-validation`, `examples/checkout-flags`, `examples/customers-masking`, `examples/sales-report`, and the shop (`examples/shop-core`, `shop-api`, `shop-worker`) that uses every utility | Real Lambda functions, runnable locally |
| `scripts/` | Commands agents and humans run (see below) |
| `skills/` | Agent skills for people who **use** the crate in their own functions |
| `.claude/skills/` | Agent skills for people who **work on** this repository |
| `llms.txt` | Short index of the public API for LLMs |

## Commands

Run these instead of improvising your own:

| Goal | Command |
| --- | --- |
| Format, lints and tests (seconds) | `scripts/check.sh --fast` |
| Everything CI checks | `scripts/check.sh` |
| Run an example end to end without AWS, and check the log, EMF and X-Ray contracts | `scripts/run-example.sh [example]` |
| Run the DynamoDB idempotency tests against an emulator (Floci, DynamoDB Local) | `AWS_ENDPOINT_URL=http://localhost:4566 AWS_REGION=us-east-1 AWS_ACCESS_KEY_ID=test AWS_SECRET_ACCESS_KEY=test POWERTOOLS_IDEMPOTENCY_DYNAMODB_TABLE=IdempotencyTable cargo test -p powertools-idempotency --all-features --test dynamodb` |
| Run the parameters AWS tests against an emulator | `AWS_ENDPOINT_URL=http://localhost:4566 AWS_REGION=us-east-1 AWS_ACCESS_KEY_ID=test AWS_SECRET_ACCESS_KEY=test POWERTOOLS_PARAMETERS_AWS_TESTS=1 cargo test -p powertools-parameters --all-features --test aws` |
| Scaffold a new utility crate | `scripts/new-utility.sh <name>` |
| Each feature of each crate compiles on its own (needs cargo-hack) | `scripts/check-features.sh` |
| Each crate builds from the files crates.io would receive | `scripts/check-package.sh` (add `--allow-dirty` before committing) |
| Build the guide from the README | `python3 -I scripts/book.py && mdbook build docs` |
| Release | Never by hand: see `RELEASING.md` (release-plz, from conventional commits) |
| Turn on the git hooks in a fresh clone | `scripts/install-hooks.sh` |

A change is done only when `scripts/check.sh` passes.

## Guardrails (deterministic, not optional)

Every layer below runs the same way every time. None of them depend on an agent's judgment.

| Layer | When it runs | What it stops |
| --- | --- | --- |
| Compiler + `[workspace.lints]` | every build | `unsafe`, missing docs, `unwrap`/`expect`/`panic!`/`todo!`/`dbg!`/`println!` in library code, `#[allow]` (use `#[expect(lint, reason = "...")]`) |
| Clippy pedantic | `check.sh` | non-idiomatic code |
| Unit, snapshot (`insta`), property (`proptest`) and doc tests | `check.sh` | behavior changes, log format changes, crashes on unusual input |
| Log and EMF contract (`scripts/verify_log_contract.py`) | `run-example.sh`, for every example | real output that breaks the Powertools key order, types, `cold_start` rules or the EMF specification |
| No-default-features build, docs build, MSRV 1.94, `cargo deny` | `check.sh` (full) | feature leaks, broken docs, too-new APIs, bad licenses or advisories |
| Guardrail self-test (`scripts/test_guardrails.py`) | `check.sh` (full) | a hook that stopped blocking what it should |
| Git `pre-commit` / `pre-push` | every commit / push | committing or pushing code that fails `--fast` / full checks |
| Claude Code hooks (`.claude/settings.json`) | every edit, shell command and stop | see below |
| CI (`.github/workflows/ci.yml`) | every push and PR | anything that got past the local layers |

Claude Code hooks:

- **After each edit of a `.rs` file:** the file is formatted and the workspace is type-checked;
  compile errors come back to the agent immediately.
- **Before finishing:** `scripts/check.sh --fast` must pass. The agent is sent back to fix the code
  up to 3 times; after that it must report the failure to the human instead of claiming success.
- **Protected files:** edits to lint tables in `Cargo.toml`, `clippy.toml`, `deny.toml`,
  `rust-toolchain.toml`, hooks, CI, `scripts/check.sh`, `scripts/verify_log_contract.py`,
  `scripts/test_guardrails.py`, `scripts/install-hooks.sh`, `LICENSE` and `*.snap` snapshots are
  blocked.
- **Blocked shell commands:** `--no-verify`, `git commit -n`, changing `core.hooksPath`, accepting
  snapshots (`INSTA_UPDATE=always`, `cargo insta accept`, `INSTA_FORCE_PASS`), silencing lints
  (`-A`, `--cap-lints`) and write commands that touch protected files.

**If a guardrail blocks you, fix the code, not the guardrail.** Changing a guardrail or accepting a
snapshot change is a human decision: stop, explain what you want to change and why, and wait.

## Rules

- **Output format is the contract.** Log keys match Powertools Python: `level`, `location`,
  `message`, `timestamp`, `service`, then the `powertools` span fields (`cold_start`,
  `function_name`, `function_memory_size`, `function_arn`, `function_request_id`,
  `xray_trace_id`), then event fields. Never rename a key without a snapshot change and a
  note in the PR.
- **Configuration comes from the same env vars as Powertools**: `POWERTOOLS_SERVICE_NAME`,
  `POWERTOOLS_LOG_LEVEL`, and later `POWERTOOLS_METRICS_NAMESPACE`, etc. Read them through a
  `from_lookup(impl Fn(&str) -> Option<String>)` constructor so tests never touch the real
  environment.
- **No `unwrap`, `expect` or `panic!` in library code.** Errors are one `thiserror` enum per
  crate. Tests may use them sparingly.
- **No `unsafe`.** The workspace forbids it.
- **Every public item has a doc comment**, and the main types have a doctest that compiles.
- **Time and output are injectable** (`Clock`, `MakeWriter`) so tests are deterministic.
- **Snapshot tests (`insta`) guard every JSON shape** a user could depend on.
- **MSRV is 1.94** for library crates. Do not use newer std APIs without raising it on purpose.
- **Each utility is its own crate** behind a feature of `powertools-lambda`; default features stay
  minimal (`logger` only).
- **Dependencies:** prefer crates already in `[workspace.dependencies]`. A new dependency needs a
  reason in the PR and must pass `cargo deny`.
- Code, docs and commit messages are in English. Conversation with the maintainer can be in Spanish.

## How a request flows through the code

1. `lambda_runtime::run` receives an invocation and calls the service.
2. `PowertoolsService::call` (common) takes the cold start flag and opens the `powertools` span with
   the `lambda_runtime::Context` fields.
3. The handler logs with `tracing::info!` and friends.
4. `PowertoolsJsonLayer::on_event` (logger) merges core keys, span fields (root to leaf, skipping
   the runtime's own spans) and event fields, and writes one line to stdout.

5. With the tracer, `XRayLayer` (tracer) turns the `powertools` span and the user's spans into
   X-Ray subsegments when they close, and `Tracer`'s hook supplies the trace header and the error.

New utilities hook into the same two places: the `powertools` span (to read invocation context)
and `PowertoolsLayer` (to run code before and after each invocation, like flushing metrics).

## Definition of done for a new utility

- [ ] Crate created with `scripts/new-utility.sh` and wired as a feature in `powertools-lambda`
- [ ] Config read from the same env vars as Powertools, with a `from_lookup` constructor
- [ ] Output compared against the Powertools Python docs for the same utility
- [ ] Unit tests, `insta` snapshots for any JSON, a doctest on the main type
- [ ] Example under `examples/` and a section in `README.md` and `llms.txt`
- [ ] A user skill under `skills/` that shows how to adopt it
- [ ] `scripts/check.sh` passes
