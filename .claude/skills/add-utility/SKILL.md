---
name: add-utility
description: Adds a new Powertools utility (metrics, tracer, parameters, batch, idempotency, or another) to this repository as its own crate behind a feature. Use when asked to start, implement or port a Powertools utility here.
---

# Add a utility to powertools-lambda

1. **Read the Powertools docs for the same utility** (Python is the reference). Write down, before
   any code: the env vars it reads, the exact output format (JSON keys, EMF structure, headers),
   limits (e.g. EMF: 100 metrics, 30 dimensions per document) and what happens at the end of an
   invocation. This list becomes the tests.
2. **Scaffold:** `scripts/new-utility.sh <name>`. It creates `crates/powertools-<name>`, the
   workspace dependency, the `<name>` feature and the `powertools_lambda::<name>` module.
3. **Design the Rust API before implementing.** Write the doctest of the main type first: how a
   user creates it, uses it in a handler and what it outputs. Prefer:
   - `tracing` spans and events for anything about the current invocation;
   - `PowertoolsLayer` (crates/powertools-common/src/layer.rs) for work before or after each
     invocation, e.g. flushing metrics; extend it with a hook rather than adding a second layer;
   - `Drop` as a safety net, never as the only way data is flushed.
4. **Config:** a `Config` with `from_env()` and `from_lookup()`, same variable names as Powertools.
5. **Tests:** unit tests for parsing and limits, `insta` JSON snapshots for every output shape,
   injected clock and writer for anything time or IO based. No real AWS calls in tests; put
   service calls behind a trait and fake it.
6. **Example:** `examples/<name>-example` with an `events.json`; it must pass
   `scripts/run-example.sh <name>-example`.
7. **Docs:** module docs with the env var table, a README row, an `llms.txt` entry and a user skill
   under `skills/powertools-rust-<name>/SKILL.md`.
8. **Done when** `scripts/check.sh` passes and every box in "Definition of done" in AGENTS.md is
   ticked.
