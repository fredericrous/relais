---
status: done
branch: prog/fleet-orchestrator/gentle-lens-relais-fabric-s-schema-start-up-line-names-the-p
repos: [relais-fabric, relais]
adrs: []
ticket: relais:fleet-orchestrator/gentle-lens-relais-fabric-s-schema-start-up-line-names-the-p
plan-id: p-01MAZGC2VCZE92TWWMJ0JF8GP8
---
# The primary's start-up lines name the Postgres cause

## Review panel

📍 relais-fabric, relais · 6 phases · 4 merge candidates · next: Phase 1 in relais-fabric. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Verdicts:** 2 approve, 2 approve-with-changes; 3 carried; words 414 → 506 (×1.22).
👉 **Decide:** none — approve if an io-only source is enough cause for non-server errors.
**Changed by review:** non-server errors show the io cause; `reconnect failed:` included; three start-up tests.
Codex (high): approve-with-changes, 1 carried.

📄 Full reviews: [sidecar](2026-12-29-schema-line-names-cause.reviews.md)

## Picture

```
postgres::Error ──> cause(&e) ──> schema: ...            exit 2
                              ──> database: ...          exit 2
                              ──> handle: ...            503, keeps serving
                              ──> reconnect failed: ...  retried

before: relais-primary: schema: db error
after:  relais-primary: schema: 23505 duplicate key value violates ...
```

These error paths of relais-primary go through one function that formats the cause.

## Context

relais-primary prints `schema: {e}` when applying the schema fails at start-up
(`crates/primary/src/main.rs`). A server error's `Display` in `postgres` is just
`db error`, so the log does not say what Postgres refused. The request path
(`crates/primary/src/http.rs`) already prints `<SQLSTATE> <message>` with an
inline match. The `database: {e}` line one step earlier has the same defect
(a wrong password or a missing database reads `db error`).

## Phases

### Phase 1: one helper for the cause (relais-fabric)

- `crates/primary/src/lib.rs`: add `pub fn cause(error: &postgres::Error) -> String`:
  `<SQLSTATE> <message>` when `as_db_error()` is some; else `error.to_string()`, followed by
  `: <source>` only when the source is a `std::io::Error` (other sources can quote the
  connection string).
- `crates/primary/src/http.rs`: the `handle:` line calls it; its inline match goes.
- `crates/primary/src/main.rs`: the `schema:` and `database:` lines call it.
- `crates/primary/src/health.rs`: `connect_bounded` maps a refused reconnect through it
  (the `reconnect failed:` line).
- `crates/primary/tests/signals.rs`: three tests that start the real binary.
  - An event trigger raises `forced schema failure` with `ERRCODE '23505'` on the
    first DDL: `lines().contains` the whole line `relais-primary: schema: 23505 forced schema failure`
    and the exit status is 2.
  - A URL naming a database that does not exist: the line starts with
    `relais-primary: database: 3D000 ` and the exit status is 2.
  - A URL on port 1: the line starts with
    `relais-primary: database: error connecting to server: ` and the exit status is 2.
- `README.md`: one sentence: a server error on the `database:`, `schema:`, `handle:` and
  `reconnect failed:` lines reads as SQLSTATE then message.

## Non-goals

- The server error's detail, hint and position: the detail can quote row values.
- The other runtime lines (`ping failed:`, `close:`).
- A release or a roll of relais-fabric: the next release carries the change.

## Code review
- relais-fabric: backend, lang:rust (tui and unix left out: the text of two error lines changes, no command, flag or exit status)
- relais: none — markdown only

## Verification

| Input | Expected |
|---|---|
| `cargo test -p relais-primary --test signals` | the three new tests pass; on `main`'s binary two fail with `db error` and the port-1 one for lack of a cause |
| `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` | exit 0 |
| the built binary with a `DATABASE_URL` on port 1 and the other required variables set | stderr line `relais-primary: database: error connecting to server: Connection refused ...`, exit 2 |

## Decision log

- The `database:` line is included: same cause, same helper, one line.

## Outcome

- `cargo test -p relais-primary`: all pass (after the rename commit). `cargo test --workspace` passed
  as relais run `run-663ba440b58ec-de8a`'s check. `cargo clippy --workspace --all-targets -- -D warnings`
  and `cargo fmt --all --check`: exit 0.
- With `main`'s `main.rs`, the three start-up tests failed: `schema: db error`, `database: db error`,
  `database: error connecting to server`.
- Built binary on port 1: `relais-primary: database: error connecting to server: Connection refused
  (os error 61)`, exit 2. A keyword URL with a spaced password: `database: invalid connection string`,
  exit 2, no part of the password.

## Implementation review

- implementation-review (opus): approve-with-changes, then approve. Fixed: `svc` renamed to `service`.
- backend (sonnet): approve. lang:rust (sonnet): approve-with-changes, then approve.
- deliberate: `prune` and `expire` keep their own SQLSTATE formatting; the plan leaves them unchanged.

<!-- panel: repos=relais-fabric,relais adds= reviewers=backend,lang:rust,tui,unix body-sha=02d0c6389ca5 -->
