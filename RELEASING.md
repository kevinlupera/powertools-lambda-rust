# Releasing

Releases are prepared by [release-plz](https://release-plz.dev): it reads the conventional
commit messages, picks the next version (with `cargo-semver-checks` for breaking changes),
writes each crate's `CHANGELOG.md` and opens a release PR. Merging that PR publishes the crates
to crates.io, in dependency order, and creates the git tags and GitHub releases. Nothing is
published on an ordinary push (`release_always = false` in `release-plz.toml`).

## Before the first release (maintainer only)

1. **Check the names.** All 13 crates (`powertools-*`) were free on crates.io on
   December 25, 2026. Names on crates.io are permanent once published. The README and each
   crate's README say that this is a community project, not affiliated with AWS.
2. **crates.io token.** Sign in to crates.io with GitHub, verify your email, and create an API
   token with the `publish-new` and `publish-update` scopes. Add it to the repository as the
   Actions secret `CARGO_REGISTRY_TOKEN`.
3. **Let Actions open PRs.** Settings → Actions → General → Workflow permissions: allow GitHub
   Actions to create and approve pull requests.
4. **Turn it on.** Add the repository variable `RELEASE_PLZ_ENABLED` with the value `true`.
   The next push to `main` opens the release PR for 0.1.0.
5. **Review and merge the release PR.** That publishes the 13 crates.

After the first release you can switch to crates.io trusted publishing (configure each crate
on crates.io for this repository and workflow, add `id-token: write` to the release job and
remove the token), since trusted publishing cannot create new crates.

## The guide

`scripts/book.py` turns the README into an mdBook in `docs/src`, and `mdbook build docs` builds
it; CI checks that it builds. To publish it on GitHub Pages: Settings → Pages → Source: GitHub
Actions, then add the repository variable `PAGES_ENABLED` with the value `true`.

## Checks that guard a release

- `scripts/check.sh`: formatting, lints, tests, docs, examples, MSRV and `cargo deny`.
- `scripts/check-features.sh`: each feature of each crate compiles on its own (`cargo hack`).
- `scripts/check-package.sh`: each crate builds from the files that would be uploaded.
- In PRs, `cargo-semver-checks` against the base branch lists breaking API changes.
