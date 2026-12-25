---
status: done
branch: prog/follow-ups/pearly-dusk-cli-probe-reuse-debug-binary
repos: [relais]
adrs: []
ticket: relais:follow-ups/pearly-dusk-cli-probe-reuse-debug-binary
plan-id: p-01MANG9TW7Z9Z3201V49JHN2BV
---
# cli-probe reuses the test build

## Review panel

👉 **Decide:** none — approve if the gate may build in the worktree being pushed when that worktree is clean and on the same tree.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:python, platform, tui, unix (sonnet). ⚠ codex: usage limit reached, not run.
**Changed by review:** `--target-dir` and `--untracked-files` pinned; every fallback says why; the `GIT_DIR` test proves its guard.
**Verdicts:** 5 approve-with-changes, then 5 approve; 2 carried; words 625 → 793 (×1.27, limits and fixes to unverifiable statements); remove 0, merge 0. A first version (`--examples` alone) was approved and withdrawn.

📄 Full reviews: [2026-12-25-cli-probe-reuses-test-build.reviews.md](2026-12-25-cli-probe-reuses-test-build.reviews.md)

## Picture

```
 git push / land
   greengate: throwaway checkout of the pushed commit, empty target/
     before  cli-probe: cargo build ----------> cold, 86 crates, every push
     after   cli-probe: cli-probe-build.sh
               worktree clean, same tree, built?
                 yes --> cargo build in the worktree, copy the binary here
                         moved meanwhile? --> cargo build here
                 no ---> cargo build here, cold as before
```

The picture shows where the probe's build runs at push today, and how the new script borrows the build of the worktree the push comes from.

## Goal

The pre-push `greenspotter cli-probe` gate stops building relais from cold on
every push: when the worktree being pushed has built the same tree, the gate
reuses that build and holds a host slot for seconds instead of minutes.

## Non-goals

- No shared `target/` across worktrees: one cargo lock for every session, and
  freshness judged by mtimes across different checkouts. No sccache: a tool
  every machine would have to install.
- A worktree that is dirty, on another commit or never built still pays the
  cold build. No commit or push gate runs `cargo test` here, so how much is
  reused depends on what the session built.
- No change to greenspotter, greengate, `greengate.conf` or the build limit.

## Stock option

- One cargo setting (a shared `target-dir`) or sccache would replace the script.
  Not taken: the first gives every session one cargo lock and judges freshness
  by mtimes across checkouts; the second is a tool to install on every machine, and
  still links and compiles what it does not cache.
- cargo has no option to reuse another checkout's build for an identical tree.

## Code review
- relais: backend, unix, platform (lang:python left out: one stdlib test file beside its siblings; tui left out: two stderr lines, no interface)

## Behaviour

Cause: greengate runs the push gates in a temporary checkout of the pushed
commit, so its `target/` is always empty. It names the source worktree in
`GREENGATE_WORKTREE`.

`greenspotter.toml` builds with `scripts/cli-probe-build.sh`, which:

- builds in the source worktree and copies `target/debug/relais` here when that
  worktree has a `target/debug`, has no change or untracked file (whatever
  `status.showUntrackedFiles` says), and its `HEAD` has the same tree as this
  checkout;
- checks the same again after the build, and builds here if the worktree moved
  meanwhile. Only the two ends are compared: an edit made and reverted during
  the build goes unseen, accepted for a warn gate;
- otherwise says why on stderr in one line and builds here, as today; run by
  hand in a worktree, it builds there;
- after a failed build of an unmoved worktree, ends stderr with a line naming
  the worktree and the command, so it survives greenspotter's 20-line tail.

greenspotter shows a build's stderr only when it fails, so on a passing push
reuse is seen only as a short hold time. The reuse takes the worktree's cargo
build lock: while a session compiles there, the gate waits for it, holding its
host slot. Exit status: 0 built, 2 an unexpected argument, else that of the
command that failed.

The build is `cargo build -q --bin relais --examples --target-dir target`. The
last flag overrides `CARGO_TARGET_DIR` and cargo's configuration, so no old
binary is copied. relais's
dev-dependencies enable the `testing` features of three workspace crates, so
without `--examples` cargo compiles 17 crates again after `cargo test`. relais
has no example, so nothing more is compiled. The features add failpoints and
test helpers, no command-line flag.

## Phases

- [x] Phase 1 — `scripts/cli-probe-build.sh`, its test
  `scripts/test_cli_probe_build.py` run by `.github/workflows/ci.yaml`, the
  `build` line of `greenspotter.toml`, and the Resolution in
  `docs/programmes/follow-ups/pearly-dusk-cli-probe-reuse-debug-binary.md`.
  The test file (14 cases, also in `make lint`) goes red when any one guard is
  removed: `unset`, `--untracked-files`, `--target-dir`, `--examples`, the
  second check.

## Decision log

- 2026-12-25 — first version: `--examples` alone, on the belief that the gate
  builds in the worktree. The rehearsal of that commit showed it building in an
  empty checkout, so the flag alone saved nothing there. Replaced by the script
  and reviewed again.
- 2026-12-25 — cargo runs in the source worktree, not here with its
  `--target-dir`, because the build bakes absolute paths of the checkout
  (`CARGO_MANIFEST_DIR`, the embedded plugin files) into what it caches.
- 2026-12-25 — after the panel, from the implementation review: the
  Stock option section, the binary copied before the second look, the tests in
  `make lint`. The reviewed design is unchanged.

## Verification

- clean `target/`, `cargo test --no-run`, then the build → compiles nothing →
  0 crates, 1 s; without `--examples`, 17 crates, 203 s.
- clean `target/`, `cargo test -p relais --no-run`, then the build → compiles
  nothing → 0 crates, 1 s.
- cold `target/`, with `--examples` → as many crates as without → 86 and 86.
- `greenspotter cli-probe` in a worktree with the tests built → five PASS, in
  seconds → five PASS, 1 s.
- gate hold time in `waits.jsonl`, relais worktrees, before → median 248 s on a
  worktree's first run (523 runs), 205 s on later ones (798 runs).
- gate hold time in the rehearsal of this branch, after → under 30 s →
  7.7 s, and 2.2 s for the final script; 404 s for the rehearsal of the first
  version (`--examples` alone, cold checkout).

## Outcome

The gate builds in the worktree being pushed and holds its host slot for
seconds when that worktree has built the same tree. The surprise: the gate never
ran in the worktree, so the first, reviewed fix saved nothing. Only the
rehearsal's hold time showed it. Left out: greenspotter kills only the script at
the build limit, so its cargo goes on.

## Implementation review

- implementation-review: approve-with-changes, then approve (delta); 5 fixed, this commit closes the sixth; 88k + 40k tokens, 64 + 34 s.
- backend: approve-with-changes twice; 3 fixed, 1 low `deliberate: the surviving cargo is greenspotter's to end, reported as a follow-up`; 57k + 22k, 59 s.
- unix: approve-with-changes, then approve; 2 fixed; 55k + 18k, 57 s.
- platform: approve, round 1; 49k, 30 s.

<!-- panel: repos=relais reviewers=backend,lang:python,platform,tui,unix body-sha=2afa03ea2012 -->
