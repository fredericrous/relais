---
status: done
branch: prog/follow-ups/f41-claim-calls-owner-claim
repos: [relais]
adrs: []
ticket: relais:follow-ups/f41-claim-calls-owner-claim
plan-id: p-01M9DSRZWRNQQ7H8SJWWPPZ2VN
---
# programme claim records a greenbelay owner claim

## Review panel
👉 **Decide:** none — approve if mirroring each own-session claim into greenbelay, silent when absent, is the bet.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet); ⚠ codex: usage limit (exit 0, no verdict).
**Changed by review:** stderr null, not captured; empty session never matches; exit-3 line names neither holder.
**Verdicts:** round 1 four approve-with-changes; round 2 four approve; 4 carried; words 1038 → 1237 (×1.19); remove 0, merge 0.
📄 Full reviews: [2026-12-09-claim-records-owner-claim.reviews.md](2026-12-09-claim-records-owner-claim.reviews.md)

## Picture
```
relais programme claim <slug> <id>      (exit 0: claimed, refreshed)
  session == $CLAUDE_CODE_SESSION_ID ?
    no  -> nothing more (a claim made for another session)
    yes -> greenbelay owner claim --ticket <repo>/<slug>/<id>
           (cwd inherited, 5 s deadline)
             0          -> silent
             absent, 2  -> silent (no greenbelay, or one without `owner`)
             other      -> one `relais: warning:` line; relais still exits 0
```
The picture shows the one rule this plan adds: a claim relais wrote is
mirrored into greenbelay's owner store when the claim is the calling
session's own, and greenbelay never changes relais's exit status.

## Goal
greenbelay records who holds a programme ticket (its owner store, record
v=1) by observing `relais programme claim` from a PostToolUse hook, an
interim observer marked `holds-until: relais calls greenbelay owner claim
--ticket itself` (greenbelay `src/hook.rs`). After this change, a `relais
programme claim` that exits 0 runs `greenbelay owner claim --ticket
<repo>/<slug>/<id>` itself, so greenbelay can delete that observer. Every
Green Harness part is optional: with no greenbelay on `PATH` the claim is
unchanged and prints nothing more.

## Non-goals
- `relais programme release`, `launch`'s claim handoff and `--end-dead`:
  they do not touch greenbelay's record (follow-ups, below).
- Deleting greenbelay's observer: greenbelay's own change, after this ships.
- `--steal`: relais's steal is never mirrored as `owner claim --steal`;
  greenbelay's steal also takes the worktree, which the person did not ask
  for. The owner claim respects a live holder, as the observer does.
- No new flag or config key; no change to any exit status or to the lines a
  driver matches (`is held by`, `stayed held for`).

## Code review
- relais: backend, lang:rust, unix (tui left out: one stderr line only)

## Behaviour
- Only after `take_ticket` returns `Claimed` (created, refreshed, took
  over, stole) and has released the programme lock: refusals and errors
  never call greenbelay, and no lock is held while it runs. The worst case
  adds 6.5 s (5 s deadline, 1.5 s grace) to a claim.
- Only when `CLAUDE_CODE_SESSION_ID` in relais's environment is set,
  non-empty, and equals the claimed session (unset or empty never
  matches). greenbelay finds its session by walking the parent processes to
  the Claude Code host, so a claim made for another session (`--session
  X`, a `RELAIS_SESSION_ID` override) would be recorded under the wrong
  one; it is skipped silently.
- The key is `<state.repo>/<slug>/<id>`: `state.repo` is the main
  checkout's directory name, the same name greenbelay derives from the
  repository's common dir (`repo_name_of`).
- The command inherits relais's cwd; stdin, stdout and stderr are null
  (never piped, so nothing can fill a pipe, and greenbelay's text never
  reaches the person); it runs in its own process group, bounded at 5 s
  (then SIGTERM, a 1.5 s grace, SIGKILL), reusing `plan_holder`'s stop
  helpers. A ticket session runs claim in its `prog/` worktree, which
  greenbelay's hook has already claimed for it, so the worktree step there
  is a refresh. A driver in the main checkout takes that worktree in
  greenbelay's store: accepted until greenbelay has a ticket-only claim
  (follow-ups). Outside any worktree greenbelay claims the ticket alone.
- Outcomes (relais's exit status, stdout and every other line unchanged):
  - exit 0: silent;
  - `greenbelay` not found, or exit 2 (an older greenbelay with no `owner`
    command, or a usage error): silent;
  - exit 3 (another session holds this worktree or the ticket there; the
    line names neither): `relais: warning: greenbelay did not record <key>:
    held by another session (exit 3); the relais claim stands`;
  - any other exit, a signal, a spawn error, or the deadline: `relais:
    warning: greenbelay did not record <key> (<exit N | killed by a signal
    | could not run: <error> | no answer in 5 s>); the relais claim
    stands`.
  The lines name no greenbelay command (ADR-0073; its refusal carries a
  `--steal` command a ticket agent could run).
- A Ctrl-C during the wait stops relais, not greenbelay (its own group):
  greenbelay finishes its two small writes within its deadline; the relais
  claim is already written. Accepted, as for the board question.

## Phases
- [x] Phase 1 — a `programme::owner_record` module (`record_ticket(key,
  timeout) -> OwnerRecord`), `plan_holder`'s `stop_board` and
  `stop_board_leftovers` renamed `stop_group_gracefully` and
  `kill_leftovers` and made `pub(crate)`, the call and its warning line in
  `claim_command` (`crates/relais/src/cli/programme.rs`); tests in
  `crates/relais/tests/programme_claims.rs`; the SPEC's claim paragraph; a
  `changes/` fragment; the ticket's Resolution in
  `docs/programmes/follow-ups/f41-claim-calls-owner-claim.md`; one commit.

## Decision log
- 2026-12-09 — inherit relais's cwd rather than run greenbelay in the map
  dir: `owner claim` claims the worktree of its cwd first and returns before
  the ticket when that worktree is held, so in the map dir (the main
  checkout) every session after the first would contend for the main
  checkout and never record its ticket.
- 2026-12-09 — gate on `CLAUDE_CODE_SESSION_ID`, not on any resolved
  session: greenbelay cannot be told which session to record.
- 2026-12-09 — warn on failure rather than stay silent: the record is what
  greenbelay's board and resume check read, and a silent miss is invisible;
  one warning line costs nothing and changes no exit.

## Follow-ups (named in the Resolution)
- `launch` hands relais's claim to the ticket session, but greenbelay's
  record still names the live driver, so the ticket session's claims warn
  exit 3: `launch` should run `greenbelay owner release --ticket` for the
  driver when it hands the claim over.
- `relais programme release` could run `greenbelay owner release --ticket`.
- greenbelay: a ticket-only `owner claim` mode (no worktree), so a driver in
  the main checkout does not take that worktree; then the observer goes.

## Verification
- Phase 1: `cargo test -p relais --test programme_claims`, with a fake
  `greenbelay` on `PATH` that logs `pwd` and its arguments per call and
  exits `$FAKE_OWNER_EXIT` for `owner` (the board fake answers as before):
  - `CLAUDE_CODE_SESSION_ID=me`, claim t1 for `me` from a cwd inside the
    repo: exit 0; one `owner claim --ticket alpha/p/t1` call logged with
    that cwd (compared canonicalised); stderr holds no `warning` and no
    `\x1b`; stdout is byte-identical to the same claim with no greenbelay;
  - the same session claims t1 again (refresh): a second owner call;
  - `CLAUDE_CODE_SESSION_ID=other`, claim for `me`: exit 0, no owner call;
  - `CLAUDE_CODE_SESSION_ID` empty, claim for `me`: no owner call;
  - no greenbelay on `PATH` (`/usr/bin:/bin`), `CLAUDE_CODE_SESSION_ID=me`:
    exit 0, stderr exactly the board's existing `could not ask greenbelay
    board … not installed` line, then the `claimed` line;
  - fake owner exits 3: claim exit 0, the exit-3 warning line, no `--steal`
    in stderr, also from the main checkout; exits 2: no warning; exits 1:
    the `exit 1` warning;
  - a refused relais claim (exit 3, held by another session): no owner call;
  - the deadline: a unit test in `owner_record` runs `record_ticket_with`
    (the program path a parameter) on a script that sleeps 30 s, with a
    1 s deadline: the outcome is `NoAnswer`, returned in under 4 s, and
    the script's `sleep` child (its pid written to a file) is gone, polled
    with `kill -0` for up to 2 s since a zombie answers it;
    a script that kills itself with SIGKILL reads `Failed(None)`.
  → observed: `cargo test -p relais --test programme_claims` 41 passed, the
  five f41 cases among them; the absent case keeps the board's existing
  `could not ask greenbelay board … not installed` line and adds nothing
  (asserted byte for byte); the exit-3 warning holds neither `--steal` nor
  `is held by`. `cargo test -p relais --lib owner_record` 3 passed (deadline
  under 4 s with the grandchild gone, SIGKILL, exit mapping; re-run on
  `ee24321ec`: 3 passed in 1.03 s). Clippy `-D warnings` passed locally on
  each commit; the commit gate deferred clippy and cargo test to CI (host busy).
- Phase 1: `cargo clippy -p relais --all-targets -- -D warnings` and
  `cargo test -p relais` pass (the pre-commit gate).
- Piloted: the built binary on a scratch repository named `f41pilot`, from
  this Claude Code session (so `CLAUDE_CODE_SESSION_ID` is set and greenbelay
  finds the host), against the real owner store: claim ticket t1, then
  `greenbelay owner show --ticket f41pilot/p/t1` names this session; then
  `greenbelay owner release --ticket f41pilot/p/t1` from the same cwd
  removes the pilot's records.
  → observed: claim exit 0, `relais: claimed f41pilot p t1`; `owner show`
  named session 2cec5ed1 (live). After a release, the same claim run as
  `relais programme $C` (non-literal, which greenbelay's observer skips)
  recorded it again, so the record is relais's own; released after, `owner
  show` then printed `no owner recorded`.
- `relais programme check docs/programmes/follow-ups` exits 0.
  → observed: exit 0 with the Resolution written.

## Implementation review
- implementation-review (opus): round 1 approve-with-changes, holds-until marker, noisier fake, Wait variant, plan text fixed; delta approve; re-run on `ee24321ec` approve-with-changes, plan row fixed here. ~155k tok, 4 min.
- backend (sonnet): approve-with-changes, deadline test and warning asserts fixed; deliberate: exit-3 text (greenbelay refreshes its own worktree), no stderr reason (the `--steal` text); delta and re-run approve.
- lang:rust (sonnet): approve-with-changes, ETXTBSY, Wait, private fn, deadline test fixed; deliberate: whole-second text, Spawn keeps String; re-run approve.
- unix (sonnet): approve-with-changes, exit-2 and Ctrl-C notes added; deliberate: stderr null; delta approve, carried to `ee24321ec`.
- Codex: not run (usage limit). About 340k tokens of review in all.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=6808841dcecd -->
