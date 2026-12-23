---
name: change-log-format
description: Changes what the Powertools logger writes (keys, order, values, new fields) in this repository safely, with snapshot review. Use for any change to crates/powertools-logger output or to the fields of the powertools span.
---

# Change the log format safely

The JSON shape is the public contract: users query it in CloudWatch Logs Insights and compare it
with Powertools Python. Treat every change as a possible breaking change.

1. Check the Powertools Python logger docs for the key you are adding or changing. Use the same
   name and type unless there is a strong reason not to.
2. Make the change in `crates/powertools-logger/src/json_layer.rs` (core keys, reserved keys,
   ignored spans) or `crates/powertools-common/src/layer.rs` (invocation keys).
3. Run `cargo test -p powertools-logger`. Snapshot tests fail and write `.snap.new` files next to
   the `.snap` files.
4. Read every `.snap.new` against its `.snap`: only the intended keys may change. Accepting is a
   human decision and the hooks block it for agents: show the human the diff and ask them to run
   `cargo insta review`. Do not edit `.snap` files by hand.
5. Update the example JSON in `README.md`, the crate docs in `crates/powertools-logger/src/lib.rs`,
   `llms.txt` and `skills/powertools-rust-logging/SKILL.md` if they show the changed key.
6. If the change is intended and the human accepted it, update `scripts/verify_log_contract.py`
   too (a protected file, so also the human's call), then run `scripts/run-example.sh`.
7. Run `scripts/check.sh`. In the PR, say whether the change breaks existing queries.
