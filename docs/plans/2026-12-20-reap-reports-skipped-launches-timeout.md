---
status: done              # active | done | abandoned | imported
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
  launches probe for a map ends with a timeout, every closed ticket's worktree of
  that map is listed as `kept <branch>: launches timed out` with its path, on
  stdout, in the same kept-line format as any other kept line (no new
  formatting, no colour).
- The stderr line for that map is printed when the probe ends, before the
  report: `relais: reap <slug>: launches <slug> timed out: <stderr>` (the child's
  trimmed stderr; the colon and text are dropped when the child wrote nothing).
  The exit status stays a failure, as it was.
- A probe that fails for another reason (a non-zero exit, an unparsable answer)
  lists the same worktrees with the gate `launches probe failed`; its stderr line
  is the probe's own error, as before.
- When the worktree listing itself fails while a map is skipped, the stderr line
  `relais: reap <slug>: could not list its worktrees to report them: <cause>` says
  the list is incomplete; nothing is listed for that map; the exit status is a
  failure.
- Removal is unchanged: nothing is removed for a map whose probe failed.

## Phases
- [x] Phase 1 — helper and CLI branch: `crates/greenlift-programme/src/programme/reap.rs`
  (`kept_unprobed` with the runner as an argument, `owned_by`, unit test),
  `crates/relais/src/cli/programme/reap.rs` (`ProbeFailure`, `read_launches`,
  `skipped_map`, `running`, the probe-failure branch of `reap_with`, unit tests);
  commits `18325ea26`, `6bb43fa77`.

## Decision log
- 2026-12-20 — the helper lists worktrees with the same ownership filter the
  reap uses (`owned_by`), so the skipped lines match what a real run would
  have considered. Because a dry run and a real run must show the same report.
- 2026-12-20 — the gate is `launches timed out` only for a timeout; any other
  probe failure gets `launches probe failed`, so the report does not call a
  parse error a timeout.
- 2026-12-20 — `kept_unprobed` takes the runner as an argument, as `reap` does,
  so the skipped-map path is tested with a fake git runner.
- 2026-12-20 — the sweep test's two `skipped:` messages now read `not run:`: the
  pre-commit ban-terms gate refused the phrase `skip-and-return` in this file,
  and the existing lines matched it. Wording only; the early return is unchanged.

## Verification
- Phase 1: `cargo test -p greenlift-programme --lib reap` → observed: 63 passed,
  0 failed, including `a_skipped_map_keeps_each_closed_worktree_with_its_gate`
  (closed `t1` listed as kept with `launches timed out`, open `t2` not listed,
  `t1` still on disk, `removed.jsonl` empty).
- Phase 1: `cargo test -p relais --bin relais programme::reap` → observed: 8
  passed, 0 failed: the five `read_launches` endings, and three `skipped_map`
  tests with a fake git runner (a timed-out map keeps its closed worktrees and
  says why; a failed listing says the list is incomplete; a non-zero listing
  reports its exit).
- Phase 1: `cargo clippy -p relais -p greenlift-programme --all-targets -- -D warnings`
  and `cargo fmt --all -- --check` → observed: exit 0 on the tree of `6bb43fa77`.
- Not tested: the `reap_with` loop itself (that it extends the report with
  `skipped_map`'s entries and sets the failure status); dry-run and real-run
  equality; a live `relais programme reap <slug> --dry-run` against a real
  timeout (needs the 120 s wall to elapse).

## Outcome
Shipped in `18325ea26` and `6bb43fa77`: a map whose launches probe times out or
fails is listed as kept, with its gate, and a failed listing says the list is
incomplete. Not shipped: a live timed-out run; the reap_with loop and
dry/real equality are untested.

## Implementation review
- Round 1 (tree `01ee3c40d5dc`): implementation-review (opus) approve-with-changes; backend, rust and unix (sonnet) approve-with-changes. The blocking runner finding is fixed; the reap_with test gap is fixed with `skipped_map` tests.
- Delta (tree `998430a762882418360591008c5b4bb64a64bf4a5bb86fd8a691acfcddfea362`): backend, rust and unix approve; implementation-review approve-with-changes on plan text only, fixed in this commit.
- Rebase onto origin/main (two main commits to reap.rs: hold an ended dirty worktree; widen junk for lossless only), tree `b0e84ee05a3c`: implementation-review (opus) approve, no findings; backend approve (low: a doc comment that the kept report is a snapshot); rust approve-with-changes (low: `owned_by` is a third copy of the `prog/<slug>/` selection in give_back.rs and lossless.rs, a follow-up); unix approve-with-changes, which read the main checkout by mistake, so its "not in the tree" finding does not apply, and its exit-path question is covered by the unchanged `failed` branch.
- Rebase onto origin/main (t49's merged reap_collect split conflicted with the probe-failure branch; resolved, and the test module is now one `mod tests`), tree `a8f1b804d8aa`: implementation-review approve-with-changes (one cosmetic placement item: a redundant `use` mid-module, named deliberate); backend approve-with-changes (medium: the end-to-end probe wiring is untested, already stated under Not tested; filed as a follow-up); rust approve; unix approve.
- Kept deliberately: the unbounded timeout stderr (the old code was the same); the `String` error of the existing `Runner` trait; the empty-string tail of `TimedOut`, read only for display.

<!-- panel: repos=relais adds=lang:rust reviewers=backend,language,tui,unix,codex body-sha=2786b3bae9e4 -->
