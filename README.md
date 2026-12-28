# powertools-lambda (Rust)

Community toolkit for AWS Lambda functions written in Rust, inspired by
[Powertools for AWS Lambda](https://docs.aws.amazon.com/powertools/).

> This is an independent community project. It is not maintained or endorsed by AWS,
> and it is not part of the official Powertools for AWS Lambda projects.

**Website and guide:** <https://kevinlupera.github.io/powertools-lambda-rust/>

## Goal

Give Rust Lambda functions the same production practices that Powertools gives Python,
TypeScript, Java and .NET, the Rust way:

1. **Same contract as Powertools.** Same log keys, environment variables and behavior, so a
   team can run Rust next to its Python or TypeScript functions and keep one set of dashboards,
   queries and alarms.
2. **Idiomatic Rust.** Built on `tracing`, tower layers and the official `lambda_runtime`, not
   ported decorators. Small binaries, no `unsafe`, one cargo feature per utility.
3. **AI first, safely.** Easy to use and extend with coding agents (skills, scripts, an agent
   guide), with deterministic guardrails (lints, tests, contract checks, hooks, CI) so neither
   people nor agents can merge something that breaks users.

Roadmap: Logger (available) → Metrics with Embedded Metric Format (available) → Tracer with
AWS X-Ray (available) → Idempotency with DynamoDB (available) → Event Handler (available) →
Parameters (available) → Batch (available) → Validation (available) → Feature Flags
(available) → Data Masking (available) → Streaming (available): every utility of Powertools for Python
that fits Rust.

Non-goals: replacing `lambda_runtime` or the AWS SDK, supporting runtimes other than AWS Lambda,
or speaking for the official Powertools projects.

## Status

| Utility | Crate | Status |
| --- | --- | --- |
| Logger | `powertools-logger` | 0.1.0, ready to try |
| Invocation context and cold start | `powertools-common` | 0.1.0, ready to try |
| Metrics (Embedded Metric Format) | `powertools-metrics` | 0.1.0, ready to try |
| Tracer (AWS X-Ray) | `powertools-tracer` | 0.1.0, ready to try |
| Idempotency (DynamoDB) | `powertools-idempotency` | 0.1.0, ready to try |
| Event Handler (API Gateway, ALB, Function URL) | `powertools-event-handler` | 0.1.0, ready to try |
| Parameters (SSM, Secrets Manager, AppConfig, DynamoDB) | `powertools-parameters` | 0.1.0, ready to try |
| Batch (SQS, Kinesis, DynamoDB Streams) | `powertools-batch` | 0.1.0, ready to try |
| Validation (JSON Schema, envelopes) | `powertools-validation` | 0.1.0, ready to try |
| Feature Flags (AppConfig, rules, rollouts, schedules) | `powertools-feature-flags` | 0.1.0, ready to try |
| Data Masking (erase, masking rules, KMS encryption) | `powertools-data-masking` | 0.1.0, ready to try |
| Streaming (S3 ranged reads, gzip, CSV, zip) | `powertools-streaming` | 0.1.0, ready to try |

## Logger

Write logs with the usual `tracing` macros. Each event becomes one JSON line with the same
keys as the Powertools for AWS Lambda (Python) logger:

```json
{"level":"INFO","location":"hello_logger:28","message":"processing order","timestamp":"2026-12-23T11:15:42.893Z","service":"orders","cold_start":true,"function_name":"hello-logger","function_memory_size":128,"function_arn":"arn:aws:lambda:us-east-1:123456789012:function:hello-logger","function_request_id":"req-1","xray_trace_id":"1-5759e988-bd862e3fe1be46a994272793","items":3,"order_id":"123"}
```

```rust,no_run
use lambda_runtime::{Error, LambdaEvent, tower::ServiceBuilder};
use powertools_lambda::{PowertoolsLayer, logger::Logger};
use serde_json::Value;

async fn handler(event: LambdaEvent<Value>) -> Result<Value, Error> {
    tracing::info!(order_id = "123", "processing order");
    Ok(event.payload)
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    Logger::from_env().init()?;
    let service = ServiceBuilder::new()
        .layer(PowertoolsLayer::new())
        .service_fn(handler);
    lambda_runtime::run(service).await
}
```

| Environment variable | Meaning | Default |
| --- | --- | --- |
| `POWERTOOLS_SERVICE_NAME` | Value of the `service` key | `service_undefined` |
| `POWERTOOLS_LOG_LEVEL` | Minimum level written; `AWS_LAMBDA_LOG_LEVEL` wins over it | `INFO` |

Logs from the runtime, HTTP, TLS and AWS SDK crates stay at `WARN` even when the function logs at
`DEBUG`; change that with `Logger::with_library_level`.

## Metrics

Record CloudWatch custom metrics with no API calls: they are written to standard output in
[Embedded Metric Format](https://docs.aws.amazon.com/AmazonCloudWatch/latest/monitoring/CloudWatch_Embedded_Metric_Format_Specification.html)
after each invocation, with the same output as Powertools.

```rust,no_run
use lambda_runtime::{Error, LambdaEvent, tower::ServiceBuilder};
use powertools_lambda::{PowertoolsLayer, metrics::{Metrics, Unit}};
use serde_json::Value;

#[tokio::main]
async fn main() -> Result<(), Error> {
    let metrics = Metrics::from_env()?.with_cold_start_metric(true);
    let recorder = metrics.clone();
    let service = ServiceBuilder::new()
        .layer(PowertoolsLayer::new().with_hook(metrics)) // flushes after every invocation
        .service_fn(move |event: LambdaEvent<Value>| {
            let metrics = recorder.clone();
            async move {
                metrics.add_metric("SuccessfulBooking", 1.0, Unit::Count)?;
                Ok::<_, Error>(event.payload)
            }
        });
    lambda_runtime::run(service).await
}
```

```json
{"_aws":{"Timestamp":1798000200000,"CloudWatchMetrics":[{"Namespace":"ServerlessAirline","Dimensions":[["service"]],"Metrics":[{"Name":"SuccessfulBooking","Unit":"Count"}]}]},"service":"booking","SuccessfulBooking":[1.0]}
```

| Environment variable | Meaning | Default |
| --- | --- | --- |
| `POWERTOOLS_METRICS_NAMESPACE` | CloudWatch namespace | required |
| `POWERTOOLS_SERVICE_NAME` | `service` dimension on every metric | none |
| `POWERTOOLS_METRICS_FUNCTION_NAME` | `function_name` dimension of the `ColdStart` metric | the function's name |
| `POWERTOOLS_METRICS_DISABLED` | `true` writes nothing | `false` |

Also: dimensions (`add_dimension`, `set_default_dimension`), metadata, high-resolution metrics,
`single_metric`, and the EMF limits (100 metrics and 100 values per document, 30 dimensions)
handled for you. A full example is in `examples/orders-metrics`.

## Tracer

Send AWS X-Ray traces from the `tracing` spans you already have. Turn on active tracing for the
function; the tracer sends subsegments over UDP to the X-Ray daemon Lambda runs, like the X-Ray
SDKs, with no collector or extension.

```rust,no_run
use lambda_runtime::{Error, LambdaEvent, tower::ServiceBuilder};
use powertools_lambda::{PowertoolsLayer, logger::Logger, tracer::{Tracer, put_annotation}};
use serde_json::Value;
use tracing_subscriber::prelude::*;

#[tracing::instrument(skip_all, fields(annotation.booking_id = %id))]
async fn confirm(id: &str) {
    put_annotation("Gateway", "stripe"); // indexed: search traces by it
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    let tracer = Tracer::from_env();
    tracing_subscriber::registry()
        .with(Logger::from_env().into_layer())
        .with(tracer.layer())
        .try_init()?;
    let service = ServiceBuilder::new()
        .layer(PowertoolsLayer::new().with_hook(tracer))
        .service_fn(|event: LambdaEvent<Value>| async move {
            confirm("b-42").await;
            Ok::<_, Error>(event.payload)
        });
    lambda_runtime::run(service).await
}
```

What you get in X-Ray, the same as Powertools:

- `## handler`: one subsegment per invocation, with the `ColdStart` and `Service` annotations.
  When the handler returns an error, it is marked as a fault with the error as its cause and as
  `handler error` metadata.
- `## <function>`: one subsegment per `#[tracing::instrument]` span inside it. Span fields named
  `annotation.<key>` become annotations and `metadata.<key>` become metadata, under the service
  name. `put_annotation` and `put_metadata` add them from code.
- Spans of the runtime, HTTP and AWS SDK crates are left out.

| Environment variable | Meaning | Default |
| --- | --- | --- |
| `POWERTOOLS_SERVICE_NAME` | `Service` annotation and metadata namespace | none |
| `POWERTOOLS_TRACE_DISABLED` | `true` sends nothing | `false` |
| `POWERTOOLS_TRACER_CAPTURE_ERROR` | Record handler errors as metadata | `true` |

Outside Lambda, or without active tracing, the tracer turns itself off. Capturing the handler's
response (`POWERTOOLS_TRACER_CAPTURE_RESPONSE`) and tracing AWS SDK calls are not there yet. A
full example is in `examples/payments-tracer`; `scripts/run-example.sh payments-tracer` runs it
against a fake X-Ray daemon and checks every subsegment.

## Idempotency

Run a handler once per request, however many times Lambda, a queue or a client retries it.
Repeats get the stored response. Records live in DynamoDB with the same layout, key format and
statuses as Powertools, so Python, TypeScript and Rust functions can share one table.

```rust,ignore
use lambda_runtime::{Error, tower::ServiceBuilder};
use powertools_lambda::PowertoolsLayer;
use powertools_lambda::idempotency::{DynamoDbStore, Idempotency, IdempotencyConfig, IdempotencyLayer};

#[tokio::main]
async fn main() -> Result<(), Error> {
    let config = IdempotencyConfig::new()
        .with_event_key_jmespath("powertools_json(body).order_id")?   // what makes a request unique
        .with_payload_validation_jmespath("powertools_json(body).amount")?; // must not change
    let idempotency = Idempotency::new(DynamoDbStore::from_env("IdempotencyTable").await)
        .with_config(config);
    let service = ServiceBuilder::new()
        .layer(PowertoolsLayer::new())
        .layer(IdempotencyLayer::new(idempotency))
        .service_fn(handler);
    lambda_runtime::run(service).await
}
```

- Table: string partition key `id`, TTL on `expiration`. Attribute names, a composite key
  (`sort_key_attr`) and `key_prefix` are configurable, as in Powertools.
- Keys look like `<function>.handler#<md5>`; the md5 is computed over the payload as Python's
  `json.dumps(sort_keys=True)` writes it, so it matches Powertools for Python.
- A duplicate that arrives while the first is running gets `AlreadyInProgress` (safe to retry);
  past the first invocation's deadline the lock is released. A handler error deletes the
  record, so a retry runs again. A changed validated field gets `Validation`.
- `Idempotency::run` wraps one piece of work instead of the whole handler, for example each SQS
  record. `MemoryStore` is for tests.

| Setting | Meaning | Default |
| --- | --- | --- |
| `with_event_key_jmespath` | Part of the event that identifies a request | whole event |
| `with_payload_validation_jmespath` | Fields that must match the stored record | none |
| `with_raise_on_no_idempotency_key` | Fail instead of skipping when the key is missing | `false` |
| `with_expires_after` | How long a response is replayed | 1 hour |
| `POWERTOOLS_IDEMPOTENCY_DISABLED` | `true` turns it off, for local tests | `false` |

Enable the `idempotency-dynamodb` feature for `DynamoDbStore`. Key expressions support field
paths, indexes, multi-select lists and hashes and `powertools_json()`; other JMESPath functions,
the local cache and `response_hook` are not there yet. A full example is in
`examples/orders-idempotency`.

## Event Handler

Route REST requests to handlers in one Lambda, with one router for API Gateway REST and HTTP
APIs, Application Load Balancers and Function URLs. It builds on `lambda_http`, which converts
each event source to an `http::Request` and the response back to that source's format.

```rust,ignore
use lambda_runtime::{Error, tower::ServiceBuilder};
use powertools_lambda::PowertoolsLayer;
use powertools_lambda::event_handler::{CorsConfig, Json, RouteRequest, Router, ServiceError, StatusCode};

async fn get_todo(request: RouteRequest) -> Result<Json<Todo>, ServiceError> {
    let id = request.path_param("todo_id").unwrap_or_default();
    find(id).map(Json).ok_or_else(|| ServiceError::not_found(format!("todo {id} not found")))
}

async fn create_todo(request: RouteRequest) -> Result<(StatusCode, Json<Todo>), Error> {
    let new: NewTodo = request.json()?; // 400 with a message when the body is not valid
    Ok((StatusCode::CREATED, Json(save(new).await?)))
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    let app = Router::new()
        .get("/todos/<todo_id>", get_todo)
        .post("/todos", create_todo)
        .with_cors(CorsConfig::new().allow_origin("https://www.example.com"));
    let service = ServiceBuilder::new()
        .layer(PowertoolsLayer::new())          // logs with cold start and request id
        .service(app.into_lambda_service());
    lambda_runtime::run(service).await
}
```

- Path parameters (`<todo_id>` or `{todo_id}`), `query`, `header`, `json` and the raw
  `lambda_http::Request` on `RouteRequest`.
- `ServiceError::bad_request`, `not_found` and the rest answer with Powertools' error body
  (`{"statusCode": 404, "message": "..."}`); unknown routes get `404 Not found` or your
  `not_found` handler; `exception_handler::<MyError>` maps your own error types.
- `with_cors` adds the CORS headers Powertools sends and answers preflight `OPTIONS` requests;
  `with_strip_prefix("/v1")` removes a custom domain base path. REST API stages are removed for
  you.
- Without the Powertools layer, `lambda_http::run(app)` also works.

Not there yet: OpenAPI and validation, compression, binary responses, route middlewares and
other event sources. A full example is in `examples/todos-api`.

## Parameters

Read settings and secrets from SSM Parameter Store, Secrets Manager, AppConfig or a DynamoDB
table, cached between invocations so a warm function does not call AWS every time.

```rust,ignore
use powertools_lambda::parameters::{AppConfigStore, GetOptions, Provider, SecretsStore, SsmStore};

// Once per execution environment, outside the handler:
let ssm = Provider::new(SsmStore::from_env().await);
let secrets = Provider::new(SecretsStore::from_env().await);
let flags = Provider::new(AppConfigStore::from_env("prod").await); // application = POWERTOOLS_SERVICE_NAME

// In the handler:
let table = ssm.get("/orders/table").await?;
let db: DbSettings = secrets.get_json("orders/db").await?;
let features: Features = flags.get_json("features").await?;
let password = ssm.get_with("/orders/db-password", &GetOptions::new().decrypt(true)).await?;
let all = ssm.get_multiple("/orders/").await?; // keys relative to the path
```

| Setting | Meaning | Default |
| --- | --- | --- |
| `POWERTOOLS_PARAMETERS_MAX_AGE` | Seconds a value stays cached | `5` |
| `POWERTOOLS_PARAMETERS_SSM_DECRYPT` | Decrypt `SecureString` parameters | `false` |
| `GetOptions::max_age`, `force_fetch`, `decrypt`, `recursive` | The same, per call | |

Enable one feature per source: `parameters-ssm`, `parameters-secrets`, `parameters-appconfig`,
`parameters-dynamodb`. `MemoryStore` replaces AWS in tests, and `ParameterStore` lets you add a
source. Not there yet: base64 and binary transforms, the module-level helpers and setting
values. A full example is in `examples/config-parameters`.

## Batch

Process SQS, Kinesis or DynamoDB Streams batches and report only the records that failed.
Without it, one bad record makes Lambda retry the whole batch: good records run twice and the
bad one blocks the queue or the shard.

```rust,ignore
use lambda_runtime::{Error, LambdaEvent};
use powertools_lambda::batch::{BatchProcessor, BatchResponse, SqsEvent, SqsRecord};

async fn process_order(record: SqsRecord) -> Result<(), Error> {
    let order: Order = record.json()?;
    charge(order).await
}

async fn handler(event: LambdaEvent<SqsEvent>) -> Result<BatchResponse, Error> {
    Ok(BatchProcessor::new()
        .with_concurrency(4)                    // optional; 1 by default
        .process(event.payload.records, process_order)
        .await?)
}
```

- Returns `{"batchItemFailures": [{"itemIdentifier": "..."}]}` with the SQS message ids, or the
  Kinesis and DynamoDB Streams sequence numbers, of the records whose handler failed. The event
  source mapping needs `FunctionResponseTypes: ["ReportBatchItemFailures"]`.
- When every record fails, the whole batch fails, like Powertools
  (`raise_on_entire_batch_failure(false)` to report them instead).
- `SqsFifoProcessor` keeps FIFO order: after a failure the rest of the batch waits, or only the
  rest of that message group with `skip_group_on_error(true)`.
- `SqsRecord::json`, `KinesisRecord::data` and `json` (base64 decoded) and `DynamoDbRecord` with
  `Keys`, `NewImage` and `OldImage` cover the usual reads.

A full example is in `examples/orders-batch`.

## Validation

Check events and responses against a JSON Schema before your code touches them, with the same
envelopes as Powertools to unwrap the payload first.

```rust,ignore
use powertools_lambda::validation::{Schema, ValidationLayer, Validator, envelopes};

let inbound = Validator::new(Schema::from_json(include_str!("../schemas/order.json"))?)
    .with_envelope(envelopes::EVENTBRIDGE)?;            // checks event.detail
let outbound = Validator::new(Schema::from_json(include_str!("../schemas/receipt.json"))?);
let service = ServiceBuilder::new()
    .layer(PowertoolsLayer::new())
    .layer(ValidationLayer::new().inbound(inbound).outbound(outbound))
    .service_fn(handler);
```

- Envelopes: `API_GATEWAY_REST`, `API_GATEWAY_HTTP`, `SQS`, `SNS`, `EVENTBRIDGE`,
  `CLOUDWATCH_EVENTS_SCHEDULED`, `KINESIS_DATA_STREAM`, `CLOUDWATCH_LOGS`, or any JMESPath with
  `powertools_json`, `powertools_base64` and `powertools_base64_gzip`. List envelopes (SQS,
  Kinesis, CloudWatch Logs) check each record.
- Errors read like Powertools: `Failed schema validation. Error: "sku" is a required property,
  Path: ["items", "1"]`, with the path, the failing rule and every problem found.
- Outside the layer: `schema.validate(&value)`, `schema.validate_json(body)` for an API body
  (map the error to `ServiceError::bad_request` in the event handler), and
  `validator.validate(&event)`, which returns the unwrapped payload.
- Any JSON Schema draft that names itself in `$schema` (2020-12 when it does not). Remote
  `$ref`s are not downloaded, so a schema cannot make the function call the internet.

A full example is in `examples/orders-validation`.

## Feature Flags

Turn features on per customer, percentage or schedule from an AppConfig document, with the
same schema as Powertools, so one document can drive Python, TypeScript and Rust functions.

```rust,ignore
use powertools_lambda::feature_flags::{AppConfigStore, FeatureFlags};
use powertools_lambda::parameters::Provider;

// Once: application = POWERTOOLS_SERVICE_NAME, environment "prod", profile "features".
let flags = FeatureFlags::new(Provider::new(AppConfigStore::from_env("prod").await), "features");

// Per request:
let context = json!({"user_id": 1205, "tier": "premium", "country": "EC"});
let new_checkout = flags.evaluate_bool("new_checkout", &context, false).await;
let perks: Vec<String> = flags.evaluate_as("premium_features", &context, Vec::new()).await;
let enabled = flags.enabled_features(&context).await; // every boolean flag that is on
```

```json
{
  "new_checkout": {
    "default": false,
    "rules": {
      "20 percent of users": {
        "when_match": true,
        "conditions": [{"action": "MODULO_RANGE", "key": "user_id", "value": {"BASE": 100, "START": 0, "END": 19}}]
      }
    }
  }
}
```

- All 19 condition actions: `EQUALS`, `NOT_EQUALS`, `KEY_GREATER_THAN_VALUE`,
  `KEY_GREATER_THAN_OR_EQUAL_VALUE`, `KEY_LESS_THAN_VALUE`, `KEY_LESS_THAN_OR_EQUAL_VALUE`,
  `STARTSWITH`, `ENDSWITH`, `KEY_IN_VALUE`, `KEY_NOT_IN_VALUE`, `VALUE_IN_KEY`,
  `VALUE_NOT_IN_KEY`, `ANY_IN_VALUE`, `ALL_IN_VALUE`, `NONE_IN_VALUE`, `MODULO_RANGE`,
  `SCHEDULE_BETWEEN_TIME_RANGE` (also across midnight), `SCHEDULE_BETWEEN_DATETIME_RANGE` and
  `SCHEDULE_BETWEEN_DAYS_OF_WEEK`, with any IANA `TIMEZONE`. `IN` and `NOT_IN` still work.
- Rules run in document order; the first whose conditions all match wins. A missing context
  key, or values that cannot be compared, never match.
- Non-boolean flags (`"boolean_type": false`) return any JSON value; `evaluate_as` reads it as
  your type.
- The document is checked against the schema before use. When the store fails, the schema is
  wrong or the flag does not exist, `evaluate` returns your default, like Powertools.
- `with_envelope("features")` reads flags from part of a larger document. Flags are cached for
  `POWERTOOLS_PARAMETERS_MAX_AGE` (5 s), and any parameters store works: AppConfig (feature
  `feature-flags-appconfig`), SSM, DynamoDB or your own.

A full example is in `examples/checkout-flags`.

## Data Masking

Erase sensitive fields before you log or return them, or encrypt a whole record with KMS, with
the behavior of Powertools data masking.

```rust,ignore
use powertools_lambda::data_masking::{AwsEncryptionSdkProvider, DataMasking, Mask, MaskingRules};

let masker = DataMasking::new();

// "*****" in place of each field.
let safe = masker.erase_fields(&customer, &["password", "address.street", "cards[*].number"])?;

// A rule per field: keep part of the value or its length.
let rules = MaskingRules::new()
    .rule("email", Mask::regex("(.)(.*)(@.*)", r"\1****\3")?)?   // a****@example.com
    .rule("cards[*].number", Mask::dynamic())?                    // **** **** **** ****
    .rule("$..password", Mask::default())?;                       // at any depth
let safe = masker.erase_rules(&customer, &rules)?;

// Encrypt with KMS (feature `data-masking-kms`); the tenant id must match to decrypt.
let kms = DataMasking::new().with_provider(AwsEncryptionSdkProvider::new([key_arn]).await?);
let ciphertext = kms.encrypt(&customer, &[("tenant_id", "t-1")]).await?;
let customer: Customer = kms.decrypt_as(&ciphertext, &[("tenant_id", "t-1")]).await?;
```

- Fields use the JSONPath that Powertools accepts: `a.b`, `[*]`, `[0]`, `[-1]`, `['key']`,
  `..name` at any depth and filters such as `[?(@.total > 100)]`. A field that matches nothing
  is an error unless you call `raise_on_missing_field(false)`.
- Masks: the default `*****` (a list becomes a list of them), `Mask::dynamic()` (keeps length
  and `-`, `_`, `.`, spaces), `Mask::custom(text)` and `Mask::regex(pattern, format)` with
  Python's `\1` groups; a value the regex does not match is masked fully, so nothing leaks.
- Encryption is the AWS Encryption SDK message format with KMS envelope encryption and its
  default committing algorithm suite, so ciphertexts move between Rust and Powertools for
  Python (checked both ways in Floci), TypeScript, Java and .NET. Give key ARNs; with several,
  any of them decrypts. Each encrypt calls `GenerateDataKey`: the Rust Encryption SDK has no
  data key cache yet.
- Encryption context pairs are checked exactly on decrypt (`ContextMismatch` otherwise). Any
  `EncryptionProvider` you write works in place of KMS.

A full example is in `examples/customers-masking`.

## Streaming

Read S3 objects larger than the function's memory: `S3Object` is a `tokio` reader that fetches
only what you read, with `Range` requests, and can seek, like Powertools' `S3Object`.

```rust,ignore
use futures_util::TryStreamExt;
use powertools_lambda::streaming::{ReadTransforms, S3Object, transform};

#[derive(serde::Deserialize)]
struct Sale { sku: String, quantity: u32, unit_price: f64 }

// Gzip CSV, row by row, into your type.
let object = S3Object::open(&s3, "bucket", "daily/2026-12-24.csv.gz").await?;
let mut sales = object.gunzip().csv::<Sale>();
while let Some(sale) = sales.try_next().await? { /* ... */ }

// Lines of a text file.
let mut lines = S3Object::open(&s3, "bucket", "app.log").await?.read_lines();
while let Some(line) = lines.next_line().await? { /* ... */ }

// One file out of a large zip: only the directory and that entry are downloaded.
let mut archive = transform::zip(S3Object::open(&s3, "bucket", "monthly.zip").await?).await?;
let entry = archive.entry_by_name("week1.csv").await?;
```

- `gunzip()` reads multi-member gzip files, `csv::<T>()` deserializes each row into a struct
  or a `HashMap<String, String>` (Python's `DictReader`), `csv_with(options)` takes a
  delimiter or no header, and `read_lines()` splits text. They work on any `tokio` reader, not
  only S3, and chain: `object.gunzip().csv()`.
- `SeekFrom::Start`, `End` and `Current` all work. A seek to a new position drops the open
  request and the next read opens one there; reading past the end makes no request.
- Ranged reads must match the `ETag` read at open (or the `version_id` you give), so an
  object that changes mid-read fails instead of mixing two versions.
- In Floci, the example `sales-report` totaled a 156 MB CSV, plain and gzipped, in a 128 MB
  function with a peak of 6 MB, and read two small files out of a zip that also holds a 20 MB
  entry, without downloading it.
- `SeekableStream` over your own `RangeSource` gives anything with ranged reads the same
  behavior. Zip entries can be stored or deflate.

## Full example: a shop with every utility

`examples/shop-api` and `examples/shop-worker` are one small shop: an HTTP API that places
orders and an SQS worker that confirms them. Together they use all nine utilities, each for a
real job: validation and idempotency on `POST /orders`, flags for a 25% rollout and discounts,
settings from SSM and Secrets Manager, partial batch failures, and logs, metrics and traces on
every step. It runs locally in memory, in [Floci](https://floci.io) with one script, and in
your AWS account with the SAM template `examples/shop-core/template.yaml`. See [`examples/shop-core/README.md`](examples/shop-core/README.md).

## Built for coding agents

This repository is meant to be used and extended with coding agents (Claude Code, Codex,
Cursor, Gemini CLI and others):

| For | What | Where |
| --- | --- | --- |
| Agents working on this repo | Rules, map, commands, definition of done | `AGENTS.md` (`CLAUDE.md` imports it) |
| Agents working on this repo | Skills: add a utility, change the log format | `.claude/skills/` |
| Agents using the crate in a function | Skills: add logging, scaffold a new function | `skills/` |
| Any LLM | Short API index | `llms.txt` |
| Anyone | One-command checks and local runs without AWS | `scripts/` |

To give your own agent the user skills, copy the folders in `skills/` into the place your agent
reads skills from (for Claude Code, `.claude/skills/` in your project or `~/.claude/skills/`).

Agents can't skip the checks. Deterministic guardrails sit at every step: strict lints
(no `unwrap`, `panic!`, `println!` or bare `#[allow]` in library code), snapshot, property and
doc tests, a log contract check on real output, git `pre-commit`/`pre-push` hooks, Claude Code
hooks that type-check after every edit, block finishing while checks fail and protect the
guardrail files themselves, and CI. See the Guardrails section of `AGENTS.md`.

Scripts:

```sh
scripts/install-hooks.sh       # once per clone: turn on the git hooks
scripts/check.sh --fast        # format, lints, tests
scripts/check.sh               # everything CI checks
scripts/run-example.sh         # run examples/hello-logger against a fake Lambda Runtime API
scripts/new-utility.sh metrics # scaffold a new utility crate behind a feature
```

## Workspace

```text
crates/
  powertools-lambda/   umbrella crate, one cargo feature per utility
  powertools-common/   configuration, cold start, PowertoolsLayer
  powertools-logger/   JSON logger (a tracing-subscriber Layer)
  powertools-metrics/  CloudWatch metrics in Embedded Metric Format
  powertools-tracer/   AWS X-Ray subsegments from tracing spans
  powertools-idempotency/  idempotent handlers with DynamoDB
  powertools-event-handler/  REST routing for API Gateway, ALB and Function URLs
  powertools-parameters/  cached SSM, Secrets Manager, AppConfig and DynamoDB values
  powertools-batch/    partial batch responses for SQS, Kinesis and DynamoDB Streams
  powertools-validation/  JSON Schema validation with envelopes
  powertools-feature-flags/  rule-based feature flags from AppConfig
  powertools-data-masking/  erase fields and encrypt with KMS
  powertools-streaming/  read large S3 objects with gzip, CSV and zip
examples/
  hello-logger/        Lambda function you can run with scripts/run-example.sh or cargo lambda
  orders-metrics/      logger and metrics together
  payments-tracer/     logger and X-Ray tracer together
  orders-idempotency/  charge an order once, with DynamoDB or in memory
  todos-api/           REST API with the event handler
  config-parameters/   settings from SSM, Secrets Manager and AppConfig (needs AWS or Floci)
  orders-batch/        SQS batch with partial failures
  orders-validation/   EventBridge events and responses checked with JSON Schema
  checkout-flags/      checkout options from feature flags (AppConfig or bundled JSON)
  customers-masking/   mask customer records in logs and encrypt them with KMS
  sales-report/        total huge gzip CSV and zip sales files from S3 with flat memory
  shop-core/           shared code, schemas, flags and Floci scripts of the shop example
  shop-api/            shop HTTP API: every utility on POST /orders
  shop-worker/         shop SQS worker: batch, validation, idempotency, secrets, flags
scripts/               check.sh, run-example.sh, new-utility.sh, fake Runtime API and X-Ray daemon
skills/                agent skills for people using the crate
.claude/skills/        agent skills for people working on this repo
```

## Development

```sh
scripts/check.sh                       # fmt, clippy, tests, docs, MSRV
scripts/run-example.sh                 # end to end run without AWS
cargo insta review                     # after an intended change to the log format
scripts/check-features.sh              # each feature on its own (cargo-hack)
scripts/check-package.sh               # each crate builds from its crates.io package
python3 -I scripts/book.py && mdbook build docs   # the guide, from this README
```

Releases are prepared by release-plz from the conventional commit messages and published when
its release PR is merged; see [RELEASING.md](RELEASING.md).

The minimum supported Rust version is 1.94 for the library crates, the same as the AWS SDK for
Rust that the DynamoDB, SSM and Secrets Manager integrations use.

## Contributing

Contributions are welcome, from people and from people working with coding agents. Read
[CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md). Report security
issues as described in [SECURITY.md](SECURITY.md), not in public issues.

## License

MIT-0, the same license as the official Powertools for AWS Lambda projects.
