# Contributing to Diagrove

Thank you for your interest. Diagrove is early, and the specs in `docs/specs/` are the
reference for how it should behave; changes that alter behaviour should change the
relevant spec in the same pull request.

## Before you start

- For anything larger than a small fix, open an issue first to agree on the approach.
- Security problems go through [SECURITY.md](SECURITY.md), not issues.
- Read [01-licensing](docs/specs/01-licensing.md). In short:
  - All code is Apache-2.0, and dependencies must be compatible: no GPL, LGPL or
    AGPL. `cargo deny check` enforces this.
  - Code ported from draw.io carries the header described there and gets a row in
    the port ledger.
  - draw.io's stencil libraries, icons and templates must never be committed.
  - Test diagrams in `corpus/` are written for this project, not copied from
    elsewhere.

## Checks

Run these before opening a pull request; CI runs them too.

```bash
cargo fmt --all -- --check
```

```bash
cargo clippy --workspace --all-targets -- -D warnings
```

```bash
cargo test --workspace
```

```bash
cargo deny check
```

```bash
scripts/check-no-upstream-assets.sh
```

The server's integration tests need Postgres 17; without `DIAGROVE_TEST_DATABASE_URL`
they are skipped. A throwaway container works:

```bash
docker run --rm -d --name diagrove-test-pg -e POSTGRES_HOST_AUTH_METHOD=trust -p 55432:5432 postgres:17
```

```bash
DIAGROVE_TEST_DATABASE_URL=postgres://postgres@127.0.0.1:55432/postgres cargo test -p diagrove-server
```

Rendering changes should not make parity worse:

```bash
cargo run --release -p diagrove-cli -- parity corpus/unit --known-failures eval/known-failures.tsv
```

## Independent judges

Some areas are verified by judges written separately from the code they judge (see
[12-evals](docs/specs/12-evals.md)): `crates/authjudge` for accounts and permissions,
the judging corpus in `corpus/judge`, and the round-trip and interaction checks. Keep
changes to a feature and changes to its judge in separate pull requests, so a judge
is never adjusted to fit the code it checks.

## Pull requests

- Keep each pull request to one change, with a description of what changed and how it
  was tested.
- Update [TRACKER.md](TRACKER.md) when a tracked task changes state.
- Write plain, precise English in code comments and docs.

By contributing you agree that your contribution is licensed under the Apache License
2.0, the licence of this project.
