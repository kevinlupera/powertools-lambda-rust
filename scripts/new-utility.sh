#!/usr/bin/env bash
# Scaffolds a new utility crate and wires it as a feature of the umbrella crate.
#
# Usage: scripts/new-utility.sh <name>     e.g. scripts/new-utility.sh metrics
# Creates crates/powertools-<name>, adds it to [workspace.dependencies] and adds a
# `<name>` feature plus a `powertools_lambda::<name>` module to crates/powertools-lambda.
set -euo pipefail
cd "$(dirname "$0")/.."

NAME="${1:-}"
if ! [[ "$NAME" =~ ^[a-z][a-z0-9]*(-[a-z0-9]+)*$ ]]; then
  echo "Usage: $0 <name>  (lowercase letters, digits and dashes, e.g. metrics)" >&2
  exit 2
fi
CRATE="powertools-$NAME"
MODULE="${NAME//-/_}"
DIR="crates/$CRATE"
if [ -e "$DIR" ]; then
  echo "$DIR already exists" >&2
  exit 1
fi

mkdir -p "$DIR/src" "$DIR/tests"
cat >"$DIR/Cargo.toml" <<TOML
[package]
name = "$CRATE"
description = "TODO: one sentence on what $NAME does for AWS Lambda functions in Rust"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
repository.workspace = true
keywords.workspace = true
categories.workspace = true

[dependencies]
powertools-common.workspace = true
thiserror.workspace = true

[dev-dependencies]
insta.workspace = true

[lints]
workspace = true
TOML

cat >"$DIR/src/lib.rs" <<RUST
//! TODO: what this utility does, which Powertools utility it mirrors, and a short example.
//!
//! Configuration (same variables as Powertools for AWS Lambda):
//!
//! | Variable | Meaning | Default |
//! | --- | --- | --- |
//! | \`TODO\` | TODO | TODO |

/// Errors returned by this crate.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// TODO: replace with real error cases.
    #[error("not implemented yet")]
    NotImplemented,
}

/// Settings for this utility, read from the environment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Config {}

impl Config {
    /// Reads the settings from the process environment.
    #[must_use]
    pub fn from_env() -> Self {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    /// Reads the settings through \`lookup\`, so tests never touch the real environment.
    #[must_use]
    pub fn from_lookup(_lookup: impl Fn(&str) -> Option<String>) -> Self {
        Self {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_defaults_without_env() {
        assert_eq!(Config::from_lookup(|_| None), Config::default());
    }
}
RUST

python3 -I - "$CRATE" "$NAME" "$MODULE" <<'PY'
import re, sys
crate, name, module = sys.argv[1:4]

root = "Cargo.toml"
text = open(root, encoding="utf-8").read()
line = f'{crate} = {{ path = "crates/{crate}", version = "0.1.0" }}\n'
anchor = 'powertools-lambda = { path = "crates/powertools-lambda", version = "0.1.0" }\n'
if line not in text:
    text = text.replace(anchor, line + anchor)
open(root, "w", encoding="utf-8").write(text)

manifest = "crates/powertools-lambda/Cargo.toml"
text = open(manifest, encoding="utf-8").read()
text = text.replace(
    'logger = ["dep:powertools-logger"]\n',
    f'logger = ["dep:powertools-logger"]\n{name} = ["dep:{crate}"]\n',
)
text = text.replace(
    "powertools-logger = { workspace = true, optional = true }\n",
    f"powertools-logger = {{ workspace = true, optional = true }}\n{crate} = {{ workspace = true, optional = true }}\n",
)
open(manifest, "w", encoding="utf-8").write(text)

lib = "crates/powertools-lambda/src/lib.rs"
text = open(lib, encoding="utf-8").read()
text += f'''
/// TODO: one line on the {name} utility. Enabled by the `{name}` feature.
#[cfg(feature = "{name}")]
pub mod {module} {{
    pub use {crate.replace("-", "_")}::*;
}}
'''
open(lib, "w", encoding="utf-8").write(text)
PY

echo "Created $DIR and the '$NAME' feature in powertools-lambda."
echo "Next: replace the TODOs, then follow the definition of done in AGENTS.md and run scripts/check.sh"
