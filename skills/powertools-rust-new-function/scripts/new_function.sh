#!/usr/bin/env bash
# Creates a new Rust Lambda function with powertools-lambda wired in.
# Usage: new_function.sh <function-name>
# Env:   POWERTOOLS_SOURCE  path to crates/powertools-lambda, or git:<url>; default crates.io 0.1
set -euo pipefail
SKILL_SCRIPTS="$(cd "$(dirname "$0")" && pwd)"

NAME="${1:-}"
if ! [[ "$NAME" =~ ^[a-z][a-z0-9]*(-[a-z0-9]+)*$ ]]; then
  echo "Usage: $0 <function-name>  (lowercase letters, digits and dashes)" >&2
  exit 2
fi
if [ -e "$NAME" ]; then
  echo "$NAME already exists" >&2
  exit 1
fi

SOURCE="${POWERTOOLS_SOURCE:-}"
case "$SOURCE" in
  "") DEP='powertools-lambda = "0.1"' ;;
  git:*) DEP="powertools-lambda = { git = \"${SOURCE#git:}\" }" ;;
  *) DEP="powertools-lambda = { path = \"$(cd "$SOURCE" && pwd)\" }" ;;
esac

mkdir -p "$NAME/src"
cat >"$NAME/Cargo.toml" <<TOML
[package]
name = "$NAME"
version = "0.1.0"
edition = "2024"
publish = false

[dependencies]
$DEP
lambda_runtime = "1.5"
serde = { version = "1", features = ["derive"] }
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
tracing = "0.1"

[profile.release]
opt-level = "z"
lto = true
codegen-units = 1
strip = true
TOML

cat >"$NAME/src/main.rs" <<'RUST'
use lambda_runtime::{Error, LambdaEvent, tower::ServiceBuilder};
use powertools_lambda::{PowertoolsLayer, logger::Logger};
use serde::{Deserialize, Serialize};

/// Input event. Replace with the real shape, or with a type from `aws_lambda_events`.
#[derive(Debug, Deserialize)]
struct Request {
    name: String,
}

/// Value returned to the caller.
#[derive(Debug, Serialize)]
struct Response {
    message: String,
}

/// Business logic, kept apart from the handler so it is easy to test.
fn greet(name: &str) -> String {
    format!("Hello, {name}!")
}

async fn handler(event: LambdaEvent<Request>) -> Result<Response, Error> {
    let name = event.payload.name;
    tracing::info!(name = %name, "greeting");
    Ok(Response {
        message: greet(&name),
    })
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    Logger::from_env().init()?;
    let service = ServiceBuilder::new()
        .layer(PowertoolsLayer::new())
        .service_fn(handler);
    lambda_runtime::run(service).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greets_by_name() {
        assert_eq!(greet("Ana"), "Hello, Ana!");
    }
}
RUST

cat >"$NAME/events.json" <<'JSON'
[
  {"name": "Ana"},
  {"name": "Luis"}
]
JSON

cat >"$NAME/README.md" <<MD
# $NAME

AWS Lambda function in Rust with Powertools structured logging.

\`\`\`sh
cargo test
scripts/run-local.sh                        # every event in events.json, no AWS needed
cargo lambda watch                          # or with cargo lambda
cargo lambda invoke --data-ascii '{"name":"Ana"}'
cargo lambda build --release --arm64        # build for Lambda
cargo lambda deploy
\`\`\`

Environment: \`POWERTOOLS_SERVICE_NAME\` (service key in logs), \`POWERTOOLS_LOG_LEVEL\` (default INFO).
MD

mkdir -p "$NAME/scripts"
cp "$SKILL_SCRIPTS/mock_runtime_api.py" "$NAME/scripts/"
cat >"$NAME/scripts/run-local.sh" <<'SH'
#!/usr/bin/env bash
# Runs the function against a fake Lambda Runtime API with every event in events.json.
# No AWS account or cargo-lambda needed. Prints log lines and responses.
set -euo pipefail
cd "$(dirname "$0")/.."
NAME="$(basename "$PWD")"
PORT="${PORT:-9009}"
WORK="$(mktemp -d)"
trap 'kill "${SERVER_PID:-}" 2>/dev/null || true; rm -rf "$WORK"' EXIT
cargo build --quiet
python3 -I scripts/mock_runtime_api.py "$PORT" events.json 2>"$WORK/responses.log" &
SERVER_PID=$!
sleep 1
COUNT="$(python3 -I -c 'import json,sys; print(len(json.load(open(sys.argv[1]))))' events.json)"
TARGET_DIR="${CARGO_TARGET_DIR:-target}"
AWS_LAMBDA_RUNTIME_API="127.0.0.1:$PORT" AWS_LAMBDA_FUNCTION_NAME="$NAME" \
AWS_LAMBDA_FUNCTION_MEMORY_SIZE=128 AWS_LAMBDA_FUNCTION_VERSION='$LATEST' \
POWERTOOLS_SERVICE_NAME="${POWERTOOLS_SERVICE_NAME:-$NAME}" \
timeout "$((COUNT + 3))" "$TARGET_DIR/debug/$NAME" || true
echo "== Responses"
cat "$WORK/responses.log"
SH
chmod +x "$NAME/scripts/"*

echo "Created $NAME. Next: cd $NAME && cargo test && scripts/run-local.sh"
