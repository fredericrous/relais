---
status: done
branch: prog/follow-ups/quaint-candle-a-held-ticket-names-its-reason-and-stops-bouncin
repos: [relais]
adrs: []
ticket: relais:follow-ups/quaint-candle-a-held-ticket-names-its-reason-and-stops-bouncin
plan-id: p-01MAV4KQ5MFVZTJ02NXYMYPQM2
---
# A held ticket names its reason

## Review panel

👉 **Decide:** none (agent ticket; approve if counting holds in events.json is right).
**Changed by review:** append-proof cap; forgiving on released tickets; demand count.
📍 relais · 2 phases · 1 merge candidate · 954 words · next: implement through relais. Panel: backend (sonnet-5-6).
**Verdicts:** 1 approve-with-changes; 14 carried; words 637 → 954 (×1.50).

## Picture

```
HELD / no report --> event --> holds[ticket] += {key, reason, class}
                                 |
                                 +-- 3rd hold --> ticket_bounced (one page)

bounced ticket:  relaunch -> exit 8    walk -> not started
judged, still held  --> ticket_held {reason, class} --> page, digest
rearm --held | --rerun --> holds forgiven, count restarts
```

Holds are recorded as sessions end; the third one blocks every automatic
relaunch until the person rearms the ticket.

## Goal

Every new `ticket_held` says why, with a class the digest counts. A ticket
that keeps coming back held stops being relaunched at the third hold and the
person is paged once with all three reasons.

## Non-goals

No per-map or machine setting for the cap. No change to the `HELD wait`
backoff (t45) or to hold review dates (hollow-pillow). Old `events.jsonl`
lines are neither rewritten nor counted. Hand-driven maps (no drive) keep no
hold history.

## Code review

- relais: backend, lang:rust, tui, unix

## Behaviour

1. **Reason and class.** Each `ticket_held` line has `reason` and `class`,
   for both writers (after a judgement run, and the dirty worktree). The
   reason is the ticket session's `HELD <reason>` line; when the session gave
   none, the judgement run's last `HELD` line; else the event's detail. It is
   one line, control characters removed, secrets replaced by the router's
   `redact`, then cut to 300 characters on a char boundary. `redact` is called
   in the `greenlift` crate: `greenlift-programme` does not depend on the
   router. Pages show the reason whole.
2. **Class.** Case-insensitive needles, first match: `dirty` (`dirty
   worktree`); `budget`; `sudo`; `secret` (`secret`, `token`, `credential`,
   `password`); `physical` (`physical`, `hardware`, `device`);
   `push-refused` (`push refused`, `push rejected`, `push failed`,
   `push-refused`); `rework`; else `other`.
3. **Recording.** Where a launch's `Held`/`Ended` event is offered
   (`drive/read.rs`), a record goes to the programme's `events.json` under the
   ticket: event key, reason, whether the reason is the session's, time, and
   whether it counts. `settle` reads the reason from it. Two repositories with
   one map slug never share it.
4. **What counts:** one launch that ended held or without a report, once per
   event key. Not counted: stranded branches, the dirty-worktree line, a
   session's `HELD wait:`, a ticket with `held_on`. A first budget hold makes
   no event. A judgement run's re-run (t45) is no new hold; a relaunched
   session that ends held again is.
5. **The third hold** (`HOLD_CAP = 3`) bounces the ticket, from the count
   alone, recorded before any append. `ticket_bounced` is then appended with
   every counted hold's reason, class and time; a `paged` mark is set only
   after the append succeeds, so a failed one is retried each pass. The page
   is `BOUNCED <programme>/<ticket>`, one numbered line per hold, then the
   `rearm` command alone on the last line, never cut. A bounced ticket's
   `ticket_held` carries `bounced: true` and pages nothing. The `ticket_held`
   page identity keeps the reason only for class `dirty`, so a session's hold
   stays one page per ticket and day.
6. **No automatic relaunch.** `programme relaunch`, and `programme launch`
   under a drive pass or an event run's grant, refuse a bounced ticket before
   asking for a host place or claiming: exit 8, one JSON line with
   `"stopped":"bounced"` on stdout, on stderr the reason and
   `next: greenlift programme rearm <programme> --held --ticket <id>`, where
   `<programme>` is unambiguous for a shared slug. An unreadable
   `events.json` exits 1 and starts nothing. The walk starts none and says
   `<id> bounced; next: <that command>` each pass. A bounced ticket leaves the ready list before demand is counted and published, and demand is refreshed when it was the last ready one. The judgement run still
   runs, so it can close finished work; its brief says to end
   `HELD person: bounced` on the refusal and never to rearm.
7. **The hand relaunch.** `rearm --held` or `--rerun` forgives the ticket's
   recorded holds (kept, so the same launch is not counted twice); the count
   restarts. It does so also when the ticket is already released or its event
   already marked (not under `--dry-run`), and when the event entry has been
   pruned. The text says `forgave N holds`. The automatic host-place release
   forgives nothing. A closed ticket's records are dropped.
8. **Digest.** After `held (N)`, one line `holds by class: <class> <n>, …`.
   A bounced ticket is listed under held as bounced, and `ticket_bounced` is
   not counted among the other kinds.

## Phases

- [x] Phase 1 — reason and class on `ticket_held`, digest count:
  `crates/greenlift-programme/src/programme/drive/holds.rs`,
  `crates/greenlift-programme/src/programme/drive.rs`,
  `crates/greenlift-programme/src/programme/drive/store.rs`,
  `crates/greenlift/src/cli/programme/drive/read.rs`,
  `crates/greenlift/src/cli/programme/drive/runs.rs`,
  `crates/greenlift/src/cli/programme/drive/steps.rs`,
  `crates/greenlift-programme/src/programme/notify.rs`
- [x] Phase 2 — the cap, its page, the refusal and the forgiving:
  `crates/greenlift/src/cli/programme/drive/start.rs`,
  `crates/greenlift/src/cli/programme/launch.rs`,
  `crates/greenlift/src/cli/programme/relaunch.rs`,
  `crates/greenlift/src/cli/programme/rearm.rs`,
  `crates/greenlift/src/cli/mod.rs`,
  `crates/greenlift-programme/src/programme/drive/brief.rs`,
  `crates/greenlift/tests/programme_drive.rs`,
  `claude-plugin/skills/programme/SKILL.md`,
  `changes/held-ticket-names-its-reason.md`

## Decision log

- 2026-12-27 — holds are counted in `events.json`, not by reading
  `events.jsonl`: the log is shared by repositories and its old lines carry no
  repository key. decided-by: agent (ADR-0080).
- 2026-12-27 — after code review: a launch whose event an older binary already
  judged does not count (no bounce on upgrade); a size handoff (last answer
  line `safe to /clear`) does not count; a hold whose `held_on` causes have
  all closed does. decided-by: agent (ADR-0080).
- 2026-12-27 — t45 re-runs are exempt (Behaviour 3). decided-by: agent
  (ADR-0080).

## Verification

Observed 2026-12-27 on the built binary (`programme_drive`, 90 passed after the rebase; unit
suites 922 and 413 passed, 0 failed).

- Phase 1: a pass over a session reporting `HELD needs a secret token=ghp_…`
  → `ticket_held` with `class: "secret"`, `bounced: true`, a `reason` starting
  `HELD needs a secret token=` and the token absent from every line.
- Phase 2: a third hold → one `ticket_bounced` with 3 holds and `rearm:
  greenlift programme rearm p --held --ticket t3`; still one after two more
  passes.
- Bounced t1, `events.jsonl` unwritable → no launch; `relaunch` exit 8 with
  `"stopped":"bounced"` and the `next:` line; `launch` under a pass exit 8;
  once writable, one `ticket_bounced` and `t1 bounced (held 3 times); next: …`.
- A broken `events.json` → `relaunch` exit 1.
- `rearm --held` on the released ticket → `forgave 3 holds`, `paged: false`;
  `--rerun --json` → `"forgiven": 3`, and the next pass says `launched t1`.
- `HELD wait: CI pending` and a ticket held on open `alpha:p/t4` → recorded
  with `counts: false`; held on closed `alpha:p/t9` → `counts: true`.
- Unit: reason fallbacks (session, judgement run, event, none), class
  needles, one page per day for judged holds, whole reason on both pages,
  demand 0 after the last ready ticket is bounced, handoff line.

## Implementation review

- implementation-review: approve-with-changes, 3 rounds; findings fixed but two, below. ~339k tokens.
- backend: approve-with-changes; fixed; one deliberate, below. lang:rust: approve.
- tui: approve. unix: approve. Profiles ~480k tokens.
- not fixed after the confirming Delta: the already-judged test cannot fail (t1 stays `DONE`); `ship.rs` guard untested.
- not fixed after the confirming Delta: the feature rule omits the size-handoff exemption.

## Outcome

Both phases landed in one commit. relais run `run-66398488c59f3-8019` wrote
it and stopped `budget_exhausted` while its test gate queued; the candidate
was applied by hand and checked: 922 + 84 + 407 tests, 0 failed.

- deliberate: demand reads 0 only when dropping bounced tickets empties the
  ready list; a map held back for another reason keeps its record, as for any
  evented ticket.
- A `programme launch` refused for a bounce gives the driver's claim back.

## Full reviews (reference)

Round 1: backend, lang:rust, tui, unix, all approve-with-changes; findings
applied. Round 2: all resolved bar one low; new medium and low findings are
carried into implementation. Codex: one high applied, one medium carried
(a cluster `fork-pr` refusal offered from `ship.rs` must count too). Backend
delta: approve-with-changes, three medium carried.

Carried into implementation:

- A `done`, `finish` or older entry with no reason reads `no reason reported`.
- Page identity of `ticket_bounced`: repository key, ticket, third hold's key.
- Forgiving clears the `paged` mark, so a later bounce pages again.
- A `ticket_held` with `reason` and no `class` keeps its old page identity.
- The digest lists bounced tickets from current `events.json` state until
  rearm or close (`notify/notifier.rs`).
- `--json` of `rearm --held` and `--rerun` carries `"forgiven": N`.
- Also touched: `read.rs`, `holds.rs`, `store.rs`, `notify.rs`, `queue.rs`,
  `ship.rs`. t45 is Behaviour 4.
- The bounced ticket leaves `ready` right after `read_frontier`; a live ticket
  map that will not start this pass records demand 0; the `bounced` line comes
  from the hold records.
- Tests: whole reason on both pages; 300 cut on a multi-byte boundary; two
  bounces in a day page twice; `programme launch` under a pass refuses; an
  unreadable `events.json` exits 1; demand reads 0 after a bounce.


<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=a382047ee0d8 -->
