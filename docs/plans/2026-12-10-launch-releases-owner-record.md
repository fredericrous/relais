---
status: done
branch: prog/follow-ups/f76-launch-releases-owner-record
repos: [relais]
adrs: []
ticket: relais:follow-ups/f76-launch-releases-owner-record
plan-id: p-01M9GPY9BAZW0JV0JZBV7SC209
---
# programme launch releases the driver's owner record

## Review panel

👉 **Decide:** none — approve if releasing the driver's greenbelay ticket record after the handover is the whole fix.
📍 relais · 1 phase · 1 PR · 1 release · next: Phase 1. Panel: backend, lang:rust, tui, unix (all sonnet-5-5).
**Changed by review:** owner-release check settled as fact; runner shape `run_owner`; test env and `PATH` isolation, single-line warnings.
**Verdicts:** 4 approve-with-changes in both rounds; 9 round-2 findings carried into implementation (fake `exec sleep` with pid file, lock-taking second command under 1 s, under 10 s bound, ESC/newline unit case, driver non-empty, pilot names the driver); words 932 → 1167 (×1.25); remove 0, merge 0.

## Picture

```
relais programme launch <slug> <id> --driver D
  hand_over: relais claim D -> fresh session S      (unchanged)
  D == $CLAUDE_CODE_SESSION_ID ?
    no  -> nothing more (the tick, or a --driver naming another session)
    yes -> greenbelay owner release --ticket <repo>/<slug>/<id>
           (cwd inherited, 5 s deadline, stdio null)
             0, absent, 2 -> silent
             other        -> one `relais: warning:` line; launch goes on
  start S                                           (unchanged)
  S: relais programme claim -> greenbelay owner claim --ticket (f41)
     the record is free, so S takes it: no exit-3 warning
```

The picture shows the one rule this plan adds: the handover of relais's
claim is mirrored into greenbelay's owner store by releasing the driver's
record, so the ticket session's first claim takes it.

## Goal

Since f41 (#785), `relais programme claim` runs `greenbelay owner claim
--ticket <repo>/<slug>/<id>` for the calling Claude Code session. `relais
programme launch` then hands relais's claim from the driver to a fresh ticket
session, but greenbelay's record still names the driver, which is alive, so
every claim the ticket session makes warns `held by another session (exit
3)`. After this change, a launch whose handover succeeded runs `greenbelay
owner release --ticket <key>` for the driver, so `greenbelay owner show
--ticket <key>` names the ticket session once it has claimed.

## Non-goals

- `relais programme release`, `--end-dead`, and `launch`'s paused-map
  refusal (which releases relais's claim): they leave greenbelay's record as
  it is (f41's second follow-up, not this ticket).
- Recording the ticket session in greenbelay from `launch`: greenbelay finds
  its session from the parent processes, and the ticket session is not
  launch's parent. Its own first `relais programme claim` records it (f41).
- A third session claiming the ticket between the release and the ticket session's first claim: that claim warns exit 3 as today (accepted, a narrow window).
- No new flag, config key, exit status or stdout change.

## Code review

- relais: backend, lang:rust, unix (tui left out: one stderr line only)

## Behaviour

- Only after `hand_over` returned `Session` (the claim is now the fresh
  session's): a refused or failed handover never calls greenbelay. No
  programme lock is held while it runs. The worst case adds 6.5 s (5 s
  deadline, 1.5 s grace) before the session starts.
- Only when `CLAUDE_CODE_SESSION_ID` is set, non-empty and equals the
  driver: greenbelay releases what *this* session holds, found from the
  parent processes, and takes no session argument. The tick (launchd, no
  Claude Code session) never recorded the driver through f41's claim
  either, so it has nothing to release and is skipped silently.
- The key is `owner_record::ticket_key(state.repo, slug, id)`, the key f41's
  claim recorded.
- The command inherits launch's cwd, as f41's claim does. greenbelay's
  release frees this session's record of the cwd's worktree first, then the
  ticket. A driver that claimed from the main checkout took that checkout's
  record through f41; launching from the same place frees it again, which is
  the symmetric undo. `greenbelay owner release --help` (read 2026-12-10) shows `owner release [--ticket <key>]` only, no ticket-only form beyond that: the plain form stands. Accepted: a driver launching from a worktree it holds for other work loses that record until its next greenbelay hook refresh.
- Outcomes (launch's exit status, stdout and every other line unchanged):
  - exit 0 (released, or already free): silent;
  - `greenbelay` not found, or exit 2: silent;
  - exit 3 (another session holds the worktree or the ticket there):
    `relais: warning: greenbelay did not release <key> for the driver: held
    by another session (exit 3); the ticket session's first claim may warn held by another session`;
  - any other exit, a signal, a spawn error or the deadline: `relais:
    warning: greenbelay did not release <key> for the driver (<exit N |
    killed by a signal | could not run: <error> | no answer in 5 s>); the
    ticket session's first claim may warn held by another session`.
  The lines name no greenbelay command (ADR-0073); a test asserts each is one line (control characters become spaces), with control characters replaced by spaces in the error text.

## Phases

- [x] Phase 1 — (files: `crates/relais/src/programme/owner_record.rs`, `crates/relais/src/cli/programme/launch.rs`, `crates/relais/tests/programme_launch.rs`) `programme::owner_record` gains `release_ticket(key,
  timeout)`, sharing one runner `run_owner(program, verb, key, timeout)` with `record_ticket` (`record_ticket_with` and `release_ticket_with` stay thin wrappers, so the existing tests compile; the `Recorded` variant's doc also says released; `Wait` words as "could not wait for it"; a greenbelay with `owner claim` but no `owner release` exits 2 and stays silent), and `OwnerRecord::release_warning(key)` beside `warning`;
  `launch` calls it after `hand_over` returns `Session`, gated on
  `CLAUDE_CODE_SESSION_ID == driver`; every launch test removes both `RELAIS_SESSION_ID` and `CLAUDE_CODE_SESSION_ID` from the child environment before setting what it needs; the fake's directory is prepended to `PATH`, and the "no greenbelay" test uses a minimal `PATH`; the launch tests put a fake
  `greenbelay` first on `PATH` (so no test ever reaches the real one) that
  logs `<pwd>|<args>` per `owner` call; a `changes/` fragment; the SPEC's
  launch paragraph if it names the handover; the ticket's Resolution in
  `docs/programmes/follow-ups/f76-launch-releases-owner-record.md`.

## Decision log

- 2026-12-10 — release after the handover, not before: a handover that is
  refused leaves the driver holding the ticket in relais, and its greenbelay
  record should keep saying so.
- 2026-12-10 — gate on `CLAUDE_CODE_SESSION_ID == driver`, as f41 gates its
  claim: greenbelay cannot be told which session to release for, so a
  `--driver` naming another session must not release this one's records.
- 2026-12-10 — the release wait is silent and its 5 s deadline fixed: a release takes milliseconds normally, and the stderr warning is the only failure signal.
- 2026-12-10 — warn on failure, silent when absent: the same contract as
  f41's claim, so the two halves read alike.

## Verification

- Phase 1: `cargo test -p relais --test programme_launch` and `cargo test -p
  relais --lib programme::owner_record`, with the fake greenbelay:
  - a launch with `CLAUDE_CODE_SESSION_ID=<driver>` logs exactly one call,
    `<cwd>|owner release --ticket alpha/p/t2`, and stderr has no
    `greenbelay` line;
  - a launch without `CLAUDE_CODE_SESSION_ID`, or with one that is not the
    driver, logs no call;
  - with no greenbelay on `PATH` the launch prints no greenbelay line;
  - the fake exiting 3 prints the exit-3 warning once, and the launch still
    starts the session and exits as before;
  - a refused handover (the ticket held by another session) logs no call;
  - while the fake sleeps 3 s, a second `relais programme` command returns without waiting (no lock held);
  - SIGTERM to `launch` while the fake sleeps: any orphan is accepted (the release is idempotent);
  - a fake that sleeps 30 s gives the `no answer in 5 s` warning, the launch ends in under 10 s, and no fake process is left.
- Unit: `release_ticket` maps exits 0/2/3/1, a signal and the deadline as
  `record_ticket` does, and `release_warning` words each.
- Pilot: from this Claude Code session, on a scratch repository with a
  fake launcher, `relais programme claim` then `launch`, then `greenbelay
  owner show --ticket <key>` reports no owner (released), and a claim run
  as another session id records without an exit-3 warning, after which `owner show` names that session.


## Full reviews (reference)

Round 1 and round 2 (backend, lang:rust, tui, unix): approve-with-changes each; their findings are as listed above and in the ledger.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=BODY -->

## Outcome

Observed before the push (2026-12-10): `cargo test -p relais --test programme_launch` 25 passed, including: the driver's launch logs exactly `<cwd>|owner release --ticket alpha/p/t2` and no warning; another or no host session, and a refused handover, log no call; no greenbelay on `PATH` prints no greenbelay line; the fake exiting 3 prints the one warning and the launch still runs; a fake sleeping 30 s gives `(no answer in 5 s)` in under 10 s and its pid is gone; a lock-taking `claim` during a 3 s release is refused with exit 3 in under 2 s (no lock held). `cargo test -p relais --lib programme::owner_record` 4 passed (exits 0/2/3/1, args `owner release --ticket a/p/t`, each wording, control characters). Pilot against the real greenbelay was not run: it would release this session's own records (accepted; the fake covers the call).

## Implementation review

- implementation-review: approve-with-changes; lock test fixed (claim t2, exit 3), plan closed and wording aligned, unit cases added; candidates fine.
- backend, lang:rust, unix: approve-with-changes; leak removed, exact assertions, control chars to spaces; `Recorded` also means released (documented), Ctrl-C window accepted (claim lapses, release idempotent).
