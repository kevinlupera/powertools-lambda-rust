# Shop example: every Powertools utility in one project

A small shop with two Lambda functions. Each utility does a real job, so you can see how they
fit together:

```text
client ──POST /orders──▶ shop-api ──put──▶ DynamoDB (orders)
                            │  └──────────send──▶ SQS ──batch──▶ shop-worker ──update──▶ DynamoDB
                            │                       └──after 2 tries──▶ dead-letter queue
                            └─ reads SSM, AppConfig; writes idempotency records, logs, metrics, traces
```

| Utility | `shop-api` (HTTP API) | `shop-worker` (SQS) |
| --- | --- | --- |
| Logger | JSON logs with request id and cold start | same |
| Metrics | `OrdersPlaced`, `OrderTotal`, `ColdStart` | `OrdersConfirmed`, `OrdersRejected` |
| Tracer | X-Ray subsegments `## place`, `## save`, annotations | `## confirm` per order |
| Event Handler | `POST /orders`, `GET /orders/<order_id>`, CORS, 404/409/422 | |
| Validation | body against `order_request.schema.json` → 422 | message against `order_message.schema.json` |
| Idempotency | a retry with the same `client_token` returns the first order; other items → 422 | each order confirmed once, even if SQS delivers twice |
| Parameters | table, queue and idempotency table from SSM in one call | payment key from Secrets Manager, cached |
| Feature Flags | express checkout (staff, 25% rollout), shipping discount (premium, Andean countries), holiday banner (date range) | express shipping for the same customers |
| Batch | | partial failures: only bad messages go back |

`shop-core` holds what both share: the order model, the schemas and the bundled flags in
`config/`, the DynamoDB and SQS calls, and `Shop::from_env`, which shows how to switch between
AWS and in-memory stores by implementing `PersistenceStore` and `ParameterStore` for an enum.

## Run it locally

No AWS needed: without `SHOP_PARAMETERS_PATH`, everything stays in memory.

```sh
POWERTOOLS_SERVICE_NAME=shop POWERTOOLS_METRICS_NAMESPACE=Shop scripts/run-example.sh shop-api
POWERTOOLS_SERVICE_NAME=shop POWERTOOLS_METRICS_NAMESPACE=Shop scripts/run-example.sh shop-worker
```

`shop-api/events.json` places an order, retries it, reuses its token with other items, sends an
invalid body, reads the order back and places a second one. `shop-worker/events.json` has two
orders, a duplicate and a bad message.

## Run it in Floci

[Floci](https://floci.io) emulates the AWS services. With Floci on `localhost:4566`:

```sh
pip install boto3
examples/shop-core/floci/run.sh
```

It creates both tables, the queue and its dead-letter queue, the SSM parameters, the secret,
the AppConfig flags, both functions and an HTTP API, then prints what happened:

```text
new order: 201 {'order_id': 'o-tok-ana-…', 'total': 37.0, 'shipping_discount_percent': 20, 'express': True}
same request again: 201 {'order_id': 'o-tok-ana-…', 'total': 37.0, 'shipping_discount_percent': 20, 'express': True}
same token, other items: 422 client_token was already used for a different order
invalid body: 422 Failed schema validation. Error: "tok-bad" is shorter than 8 characters, Path: ["client_token"]
second customer: 201 {'order_id': 'o-tok-luis-…', 'total': 44.5, 'shipping_discount_percent': 10, 'express': False}
unknown order: 404 order o-nope not found
order status after the worker: {'o-tok-ana-…': 'CONFIRMED', 'o-tok-luis-…': 'CONFIRMED'}
dead letter queue: ['{"order_id": "broken", "total": -1}']
```

## Deploy it to AWS

Create these resources (the Floci script is a working list of the calls):

- DynamoDB table for orders, partition key `order_id` (string).
- DynamoDB table for idempotency, partition key `id` (string), TTL on `expiration`.
- SQS queue with a dead-letter queue, and an event source mapping to `shop-worker` with
  `FunctionResponseTypes: ["ReportBatchItemFailures"]`.
- A Secrets Manager secret with the payment key.
- SSM parameters under one path, such as `/shop`: `orders-table`, `orders-queue-url`,
  `idempotency-table` and `payment-secret` (the secret's name).
- AppConfig application `shop`, environment `prod`, freeform profile `features` with
  `config/features.json`.
- Both functions on `provided.al2023` (build with `cargo lambda build --release`), active
  tracing on, and these variables: `POWERTOOLS_SERVICE_NAME=shop`,
  `POWERTOOLS_METRICS_NAMESPACE=Shop`, `SHOP_PARAMETERS_PATH=/shop`,
  `APPCONFIG_ENVIRONMENT=prod`.
- An HTTP API with a Lambda proxy integration to `shop-api`.

Permissions: `ssm:GetParametersByPath`, `appconfig:StartConfigurationSession` and
`appconfig:GetLatestConfiguration`, `dynamodb:PutItem`, `GetItem`, `UpdateItem` and
`DeleteItem` on both tables, `sqs:SendMessage` for the API, the SQS consumer actions for the
worker, and `secretsmanager:GetSecretValue` on the secret for the worker.
