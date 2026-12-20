---
status: active            # active | done | abandoned | imported
plan-id: p-01MA8AR6J5YXDDZG6ZX2HEVX49
branch: prog/fleet-orchestrator/t50-reap-reports-skipped-launches-timeout
repos: [relais]           # every repository the plan touches
adrs: []                  # records this plan adds or relies on
ticket: relais:fleet-orchestrator/t50-reap-reports-skipped-launches-timeout
---
# Reap reports a map skipped by a timed-out launches probe

## Review panel
👉 **Decide:** none — approve if the failed-probe report is the contract: every closed worktree of the map is kept, and a dry run and a real run share one ownership filter.
📍 relais · 1 phase · 639 words · next: commit the plan, then the code. Panel: backend, rust, tui, unix (sonnet-5-5); codex (gpt-6-astra).
**Changed by review:** the timeout and other failures get separate gates; a failed listing is a stderr line; Verification names what is untested.
📄 Full reviews: `docs/plans/2026-12-20-reap-reports-skipped-launches-timeout.reviews.md`
**Verdicts:** round 1 and round 2: 4 approve-with-changes each; final body: backend approve. 2 carried into implementation (see full reviews); words 449 → 639 (×1.42); remove 0, merge 0.

## Goal
A map whose `relais programme launches` probe times out (or fails) is no
longer skipped silently. Its closed tickets' worktrees appear in the reap
report as `kept <branch>: launches timed out`, so `0 kept` no longer hides
them. A dry run and a real run use the same ownership filter (`owned_by`);
their equality is argued here, not tested.

## Non-goals
- No change to which worktrees are removable: the probe still gates removal,
  and a map whose probe failed removes nothing.
- No retry or longer wall for the probe; the 120 s `LAUNCHES_WALL` stays.
- The t49 uncommitted change to `reap_with` (the `reap_collect` split) is not
  touched here; a rebase onto it is left to whichever branch merges second.

## Code review
- relais: backend, lang:rust, unix (tui left out: no interface change)

## Behaviour
- `relais programme reap --all` and `relais programme reap <slug>`: when the
  launches probe for a map ends with a timeout, every closed ticket's worktree
  of that map is listed as `kept <branch>: launches timed out` with its path,
  on stdout, in the same kept-line format as any other kept line (no new
  formatting, no colour).
- The stderr line for that map is printed when the probe ends, before the
  report: `relais: reap <slug>: launches <slug> timed out: <stderr>`
  (the child's stderr, trimmed; dropped when the child wrote nothing). The exit status stays a
  failure, as it was.
- A probe that fails for another reason (a non-zero exit, an unparsable
  answer) lists the same worktrees with the gate `launches probe failed`, and
  its stderr line is the probe's own error, as before.
- When the worktree listing itself fails while a map is skipped, the stderr
  line `relais: reap <slug>: git worktree list exit <n>` says so; nothing is
  listed for that map and nothing is hidden.
- Removal is unchanged: nothing is removed for a map whose probe failed.

## Phases
- [ ] Phase 1 — helper and CLI branch: `crates/greenlift-programme/src/programme/reap.rs`
  (`kept_unprobed`, `owned_by`, unit test), `crates/relais/src/cli/programme/reap.rs`
  (`ProbeFailure`, `read_launches` as the pure mapping of each probe ending,
  `running`, the probe-failure branch of `reap_with`, unit tests); one commit.

## Decision log
- 2026-12-20 — the helper lists worktrees with the same ownership filter the
  reap uses (`owned_by`), so the skipped lines match what a real run would
  have considered. Because a dry run and a real run must show the same report.
- 2026-12-20 — the gate is `launches timed out` only for a timeout; any other
  probe failure gets `launches probe failed`, so the report does not call a
  parse error a timeout.

## Verification
- Phase 1: `cargo test -p greenlift-programme --lib reap` → observed: 63 passed,
  0 failed, including `a_skipped_map_keeps_each_closed_worktree_with_its_gate`
  (closed `t1` listed as kept with `launches timed out`, open `t2` not listed,
  `t1` still on disk, `removed.jsonl` empty).
- Phase 1: `cargo test -p relais --bin relais programme::reap` → observed: 5
  passed, 0 failed: a timeout gives `launches timed out` with its stderr, a
  timeout with no stderr has no trailing colon, a non-zero exit gives
  `launches probe failed` and not the timeout gate, an unparsable answer gives
  `launches probe failed`, an empty answer is no ticket at work.
- Phase 1: `cargo clippy -p relais -p greenlift-programme --all-targets -- -D warnings`
  and `cargo fmt --all -- --check` → observed: exit 0.
- Not tested: the `reap_with` wiring (the probe-failure branch extends the
  report and sets the failure status); dry-run and real-run equality; the
  listing-failure stderr line; the `relais: reap <slug>:` prefix; the stdout
  kept-line format. Each is read from the code, not run. A live
  `relais programme reap <slug> --dry-run` against a real timeout needs the
  120 s wall to elapse and is not run either.

## Outcome
Filled when the plan closes.

<!-- panel: repos=relais adds=lang:rust reviewers=backend,language,tui,unix,codex body-sha=2786b3bae9e4 -->
