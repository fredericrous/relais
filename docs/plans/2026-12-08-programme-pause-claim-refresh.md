---
status: done
branch: prog/fleet-orchestrator/t29-paused-map-claim-refresh
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/t29-paused-map-claim-refresh
plan-id: p-01M9BK92M562KMJ0RRDBZ4A2JZ
---
# A pause does not cut off a session already on its ticket

## Review panel
👉 **Decide:** none — approve if a holder's own refresh exiting 0 on a paused map is the bet.
📍 relais · 2 phases · 1 PR · next: Phase 1, the holder's refresh on a paused map. Panel: backend, rust, tui, unix (sonnet); Codex (gpt-6-astra).
**Changed by review:** the holder check is limited to a live work claim; the exit-8 docs are named; tests assert stdout and stderr.
**Verdicts:** round 1 four approve-with-changes; round 2 one approve, three approve-with-changes; Codex approve-with-changes. Carried into implementation: the medium and low items in Full reviews. Words 486 → 760 (×1.56), mostly fixes to wrong or unverifiable statements.

## Picture
```
claim on a paused map
  holder refreshes its own ticket   -> exit 0, claim refreshed
  any other claim (new, or held)    -> exit 8, nothing written
```
The picture shows the one rule this plan changes: a holder's refresh passes a paused map, and every other claim stays refused.

## Goal
A `pause` key stops new work on a programme. Today `relais programme claim`
refuses every claim on a paused map with exit 8, including the refresh a
session makes at each commit on a ticket it already holds, so a session
that was running when a pause landed cannot refresh its claim. After this
change the holder's own refresh exits 0 on a paused map. Every other claim
on a paused map is still refused with exit 8.

## Non-goals
- Lifting or re-reading the pause: `pause.rs` and the readers (`frontier`,
  `list`, `next`, `watch --resume`) keep their behaviour.
- Ticket Resolution gating, claim expiry, or the `--steal` path beyond the
  holder's own ticket.
- The follow-ups map's own pause (t16 lands the key there; no edit here).
- `relais programme launch`, which does not read the pause: a driver that
  claimed a ticket before the pause can still launch it.

## Code review
- relais: backend, lang:rust, unix, tui

## Behaviour
- A paused map, a ticket the session holds as a live `work` claim:
  `relais programme claim <slug> <id>` exits 0 and refreshes the claim. Stdout
  is empty; stderr carries the existing `relais: refreshed your claim on …`
  line and no `is paused:` line. As on any successful claim, the session's
  other work claims are refreshed too. A work claim older than
  `WORK_HOLD_SECS` (8 h) is no longer held: it gets exit 8.
- A paused map, `--steal` on the holder's own ticket: a refresh, exit 0.
  `--steal` on any other ticket: exit 8, the existing claim unchanged.
- A paused map, a ticket the session does not hold (a new claim, or a ticket
  another session holds): exit 8, the `is paused:` line on stderr, no claim
  file written. Unchanged.
- A paused map, a `handoff` claim held by the session: exit 8, not a takeover.
- A paused map, a held ticket that is no longer open: the usage error an
  unpaused map gives.
- A paused map whose status refuses (proposed, abandoned, invalid): the
  status refusal still wins, as before.
- An unpaused map: unchanged.

## Phases
- [x] Phase 1 — the holder's refresh passes a paused map, every other
  claim is still refused, with a test for each; the exit-8 sentence in the
  docs states the holder's exception: `crates/relais/src/cli/programme.rs`,
  `crates/relais/tests/programme_claims.rs`, `docs/SPEC.md`,
  `claude-plugin/skills/programme/SKILL.md`; one commit
- [x] Phase 2 — the ticket's Resolution and a user-visible changes fragment:
  `docs/programmes/fleet-orchestrator/t29-paused-map-claim-refresh.md`,
  `changes/t29-paused-claim-refresh.md`; one commit

## Decision log
- 2026-12-08 — the holder check reuses `holds_own_claim`, read after the
  pause is resolved and before refusing, because the ticket's own Look-at
  names the `pause` resolver and `claim`. It passes only this session's live
  `Kind::Work` claim: `holds_own_claim` also matches a `handoff`, which
  `claim_work` would turn into a takeover. A new claim by the holder on a
  paused map is still refused: the ticket asks for refresh only.
- 2026-12-08 — the holder check is read without the claim lock. A release or
  another session's `--steal` between it and `take_ticket` is an accepted
  window of one command long.
- 2026-12-08 — correction, replacing the first entry above: the holder check
  is `holds_live_work_claim`, a separate match on `Store::claims_of` for a live
  `Kind::Work` claim of this session on this ticket. `holds_own_claim` is
  unchanged, because it also matches a `handoff` and decides whether the board
  is asked. The lock window is named here, in the ticket Resolution, and in a
  `holds-until:` comment at the check, which the fix commit `0acd12eca` added
  after the round-1 implementation review.

## Verification
- Phase 1: `cargo test -p relais --test programme_claims`:
  - a holder claims before the map is paused, the test backdates the claim's
    `refreshed_at` (times are whole seconds), and the second claim on the
    paused map exits 0, moves `refreshed_at`, prints `refreshed your claim`
    on stderr, prints no `is paused`, and leaves stdout empty;
  - another session's claim of the same ticket exits 8, with and without
    `--steal`, each stderr starting `p is paused:`, and the holder's claim
    file is byte-identical afterwards;
  - the holder's claim of another ticket exits 8 and writes no claim file;
  - the holder's `--steal` on its own ticket exits 0;
  - the holder's `handoff` claim on a paused map exits 8;
  - the holder's claim backdated past `WORK_HOLD_SECS` exits 8;
  - on an abandoned map the holder gets the status refusal, not the pause line;
  - s1 holds `q/t1` (unpaused) and claims `p/t1` on the paused `p`: exit 8,
    the `p is paused:` line, claim files unchanged.
  → observed: 36 passed, 0 failed, the seven new cases among them, on the
  fix commit `0acd12eca`; each refusal left the claim files byte-identical.
- Phase 1: `cargo test -p relais` (full crate) passes. → observed on the fix
  commit `0acd12eca`: clippy with `-D warnings` and `cargo test -p relais` exit
  0; 2058 tests passed, 0 failed. The earlier run on `ac16ead67` had 2057.
- Phase 2: `relais programme check --with-ref origin/main
  docs/programmes/fleet-orchestrator` exits 0 after the Resolution. → observed:
  `relais programme check docs/programmes/fleet-orchestrator` exits 0 in the
  worktree. The `--with-ref origin/main` form reads the map from origin/main,
  which this branch has not reached yet, so it was not run.

## Outcome
Shipped as `ac16ead67` (the holder's refresh passes a paused map; every other
claim is still refused), `4ebcb1017` (the ticket's Resolution and the changes
fragment), and `0acd12eca` (review fixes: the lock-window comment, the
cross-programme test, stronger assertions). The ticket closed as a `task`.
The claim help names the exception and not the exit 2 of a held ticket closed
since: that case is not a claim, and the help says so in no other way; left as
it is, deliberately.

## Implementation review
- approve-with-changes, round 1, `opus`, tree `81f7eeec`: four findings.
  Fixed: phases ticked, verification observed, Decision log corrected, and a
  `holds-until:` comment at the lock window (fix commit `0acd12eca`). 47.3k
  tokens, 45 s.
- Delta, tree `54adce85`: `rust`, `unix`, `tui` approve; `backend` and the
  implementation review approve-with-changes on record wording only, fixed in
  the ticket Resolution, this plan, and the seven-case count. Deliberate, with
  reasons: an I/O error reading another programme's claims fails closed (non-zero
  exit, nothing written); no `next:` line after a pause refusal, because `next
  --from` parks on the same paused map.

## Full reviews (reference)
- Round 1 (first body): tui approve-with-changes (22.6k tokens, 49 s); backend approve-with-changes (50.8k, 73 s); unix approve-with-changes (33.5k, 76 s); rust approve-with-changes (49.0k, 84 s). Findings accepted and applied; the high was the docs exit-8 sentence.
- Round 2 (body `58dac6a3c1ce`): tui approve (30.3k, 48 s); rust approve-with-changes (53.4k, 58 s); backend approve-with-changes (40.6k, 83 s); unix approve-with-changes (52.1k, 89 s). No high or blocking finding, so no body edit. Carried into implementation: closed held-ticket test; a separate Work-only match for the holder check, `holds_own_claim` unchanged; lock-window consequences; SPEC sentence on unapproved-map exit 8; a verification entry for the doc edits.
- Codex final review (gpt-6-astra, high): approve-with-changes. Medium, carried into implementation: a claim left by SessionEnd with an `ended/<session>` tombstone must not be revived by the paused exemption; guard it with a live-claims check and test it.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=58dac6a3c1ce -->

