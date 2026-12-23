# Security policy

## Reporting a vulnerability

Please do not open a public issue for security problems.

Report them privately with GitHub's
[private vulnerability reporting](https://github.com/kevinlupera/powertools-lambda-rust/security/advisories/new)
for this repository. Include what you found, how to reproduce it and which versions are
affected. You will get an answer as soon as the maintainer can review it, and credit in the
advisory if you want it.

## Scope

This library runs inside users' Lambda functions and writes their logs, so these are in scope:

- Anything that could leak data from one invocation into another, or into logs it should not
  reach.
- Log injection: input that breaks the one-JSON-object-per-line format.
- Panics or unbounded memory use triggered by event data.
- Vulnerable dependencies (also checked by `cargo deny` in CI).

## Supported versions

Only the latest released version receives security fixes until 1.0.
