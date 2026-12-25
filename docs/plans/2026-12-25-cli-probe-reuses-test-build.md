---
status: active
branch: prog/follow-ups/pearly-dusk-cli-probe-reuse-debug-binary
repos: [relais]
adrs: []
ticket: relais:follow-ups/pearly-dusk-cli-probe-reuse-debug-binary
plan-id: p-01MANG9TW7Z9Z3201V49JHN2BV
---
# cli-probe reuses the test build

## Review panel

👉 **Decide:** none — approve if reusing the test build, not a shared `target/`, is the right fix.
📍 relais · 1 phase · next: Phase 1. Panel: backend (sonnet). ⚠ codex: usage limit reached, not run.
**Changed by review:** an "after" hold-time row; a `-p relais` check; the limit of the reuse stated in Non-goals.
**Verdicts:** 1 approve-with-changes, then approve; 0 carried; words 453 → 516 (×1.14); remove 0, merge 0.

📄 Full reviews: [2026-12-25-cli-probe-reuses-test-build.reviews.md](2026-12-25-cli-probe-reuses-test-build.reviews.md)

## Picture

```
 before   cargo test ----------> workspace crates, `testing` features on
          cli-probe build -----> same crates again, features off (208 s)

 after    cargo test ----------> workspace crates, `testing` features on
          cli-probe build -----> reuses them (1 s)
```

The picture shows the pre-push probe building the same crates a second time today, and reusing the test build after the change.

## Goal

The pre-push `greenspotter cli-probe` gate stops recompiling the workspace in a
worktree whose tests were already built for the same tree, so it holds a host
slot for seconds instead of minutes there.

## Non-goals

- No shared `target/` across worktrees: path crates are keyed by their path,
  so the workspace crates would still rebuild, and builds would queue on one
  cargo lock. No sccache: a tool every machine would have to install.
- A worktree where no test was built still pays the full build, and crates
  edited since the last test build are recompiled. No commit or push gate runs
  `cargo test` here, so reuse depends on the session having run it.
- No change to greenspotter, `greengate.conf` or the build limit.

## Code review
- relais: none — one build argument in a TOML file and one ticket file

## Behaviour

`greenspotter.toml` builds with
`cargo build -q --bin relais --examples`.

Cause: relais's dev-dependencies enable the `testing` features of three
workspace crates. `cargo test` builds with them on, `cargo build --bin relais`
with them off, so the two share only the registry crates. Asking for the
example targets makes cargo resolve the dev-dependency features too. relais has
no example, so nothing more is compiled. The probed binary is then the one the
integration tests run; the features add failpoints and test helpers, no
command-line flag.

A comment above `build` states why `--examples` is there.

## Phases

- [ ] Phase 1 — the build argument and its comment in `greenspotter.toml`; the
  Resolution in
  `docs/programmes/follow-ups/pearly-dusk-cli-probe-reuse-debug-binary.md`

## Decision log

- 2026-12-25 — `--examples`, not a shared target directory or sccache, because
  the measured cost is the feature mismatch, not the empty `target/` alone.
- 2026-12-25 — no automated test: one would have to run two cargo builds. The
  ticket asks for a test or a measurement; this is the measurement.

## Verification

- `cargo test --no-run`, then the old build, same tree → recompiles → 17
  crates, 208 s (1-min load 47, 4 jobs), before the change.
- `cargo test --no-run`, then the new build, same tree → compiles nothing →
- cold `target/`, new build → no more crates than the old build's 86 →
- clean `target/`, `cargo test -p relais --no-run`, then the new build →
  compiles nothing →
- `greenspotter cli-probe` in a worktree with the tests built → five PASS, in
  seconds →
- `waits.jsonl` hold time of the gate, relais worktrees, before → median 248 s
  on a worktree's first run (523 runs), 205 s on later ones (798 runs).
- `cargo test --no-run`, then push this branch, gate hold time in
  `waits.jsonl`, after → under 30 s →

## Outcome

<!-- panel: repos=relais reviewers=backend body-sha=c5bf153c1c28 -->
