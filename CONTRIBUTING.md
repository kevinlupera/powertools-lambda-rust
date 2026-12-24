# Contributing

Thanks for helping. This project aims to give Rust Lambda functions the same practices as
Powertools for AWS Lambda, in idiomatic Rust, with guardrails that keep users safe. Every rule
below serves one of those three goals (see the Goal section of the [README](README.md)).

By taking part you agree to follow the [Code of Conduct](CODE_OF_CONDUCT.md).

## Before you start

- **Small fixes** (typos, docs, a clear bug with a test): open a pull request directly.
- **New utilities, new public APIs or changes to the log format:** open an issue first and
  describe the design. The log format and env vars are a public contract, so they are agreed
  before code is written.
- Check the [roadmap](README.md#goal) and open issues to avoid duplicate work.

## Set up

```sh
git clone https://github.com/kevinlupera/powertools-lambda-rust
cd powertools-lambda-rust
scripts/install-hooks.sh        # pre-commit and pre-push checks
scripts/check.sh                # everything CI runs
```

You need stable Rust (installed by `rust-toolchain.toml`) and Python 3 for the helper scripts.
Optional: `rustup toolchain install 1.94` for the MSRV check, `cargo install cargo-deny` and
`cargo install cargo-insta`.

## Making a change

1. Create a branch from `main`.
2. Make the change with tests. Run `scripts/check.sh --fast` while you work.
3. Run `scripts/check.sh` before you push. The pre-push hook runs it for you.
4. Open a pull request and fill in the template.

### Rules the checks enforce

- No `unsafe`, `unwrap`, `expect`, `panic!`, `todo!`, `dbg!` or `println!` in library code.
- Every public item is documented, and main types have a doctest that compiles.
- Lint exceptions use `#[expect(lint, reason = "...")]`, never `#[allow]`.
- Code is formatted with `cargo fmt` and passes `clippy` pedantic with no warnings.
- Library crates build on Rust 1.94 (the MSRV).

### Rules reviewers check

- **Powertools compatibility.** Names of keys, env vars and behavior match Powertools for AWS
  Lambda (Python is the reference). Say in the PR where you checked.
- **Log format changes** are breaking changes for users' queries and alarms. They need an issue,
  updated `insta` snapshots that a maintainer accepts with `cargo insta review`, and an update to
  `scripts/verify_log_contract.py`.
- **New dependencies** need a reason in the PR and must pass `cargo deny`.
- **New utilities** follow the definition of done in [AGENTS.md](AGENTS.md) and start from
  `scripts/new-utility.sh <name>`.
- Code, comments, docs and commit messages are in English. Issues and discussions can be in
  English or Spanish.

### Commits and pull requests

- Use [Conventional Commits](https://www.conventionalcommits.org/): `feat(logger): ...`,
  `fix(common): ...`, `docs: ...`, `test: ...`, `ci: ...`, `chore: ...`. Mark breaking changes
  with `!` (`feat(logger)!: ...`) and explain them in the body.
- One topic per pull request. Keep it reviewable.
- Never bypass the hooks (`--no-verify`). If a hook is wrong, fix it in its own pull request.

## Working with coding agents

Pull requests written with Claude Code, Codex, Cursor, Gemini CLI or other agents are welcome.

- The agent guide is [AGENTS.md](AGENTS.md); `CLAUDE.md` imports it. Contributor skills live in
  `.claude/skills/`.
- The same checks apply to every line, whoever wrote it. The Claude Code hooks in
  `.claude/settings.json` also stop agents from editing guardrail files, skipping hooks or
  accepting snapshot changes.
- **You are responsible for what you submit.** Read and understand every change before you open
  a pull request, and be ready to explain it.
- Say in the pull request if an agent wrote a significant part of it.
- Changes to guardrails (lints, hooks, CI, snapshots, `scripts/check.sh`) must be made and
  justified by a person, in a pull request of their own.

## Releases

Maintainers release with semantic versioning. Until 1.0, minor versions may contain breaking
changes, always listed in the changelog.

## License

By contributing, you agree that your contributions are licensed under the project's
[MIT-0 license](LICENSE).
