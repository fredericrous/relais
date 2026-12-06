---
status: done
plan-id: p-01M94VFFZ1BWM1TDVB0QE8HY1X
branch: feat/standing-yields-ticket-demand
repos: [relais]
adrs: []
---
# Tickets before follow-ups: standing maps leave slots for ticket demand

## Review panel

👉 **Decide:** none. Approve if you accept that follow-ups idle while a ticket driver waits or is live with ready work.
📍 relais · 2 phases · 1 release · next: Phase 1. Panel: backend, lang:rust, architect, po, tui, unix (sonnet), codex.
**Changed by review:** the corrupt record ages out by mtime. The cushion now needs a fresh record from a live driver (no scan) and combines with demand as a max. Demand is the unclaimed ready count, refreshed every 2 min (Codex race fix).
**Verdicts:** backend approve (final); 5 approve-with-changes; codex rework → applied. 17 carried; words 868 → 1479 (×1.70, the person's demand-aware rework).
📄 Full reviews: [2026-12-06-tickets-before-follow-ups.reviews.md](2026-12-06-tickets-before-follow-ups.reviews.md)

## Picture

```
 today                               after this plan
 -----                               ---------------
 follow-ups driver --claims--> 4/4   ticket driver --capacity --ready 3-->
 ticket driver ---capacity--> 0        ready 3, unclaimed --writes--> want
   (waits up to 30 min)                                              |
                                     follow-ups driver <--reads------'
                                     free = cap - held - max(ready, cushion)
```

A follow-ups driver used to take every host slot, so ticket drivers
waited. After this plan, it leaves exactly the slots that waiting ticket
drivers asked for, or at least one slot while a ticket driver is live. It
uses the whole host when no ticket driver is live.

## Context

This plan comes from the person's own report: "all slots busy with follow
ups, but tickets are more important than follow ups." It has no
follow-ups ticket, and the plan lands as the first commit.

Programme drivers share the host's slots first-come, first-served. `relais
programme capacity` (`judge` in `crates/relais/src/programme/capacity.rs`)
gives each driver the host cap, less its own tickets in flight, less the
slots others hold. The follow-ups map (`status = "standing"`) has dozens of
ready tickets, so its driver can fill every slot.

The person first chose "reserve + yield", then asked for smarter
behaviour: **demand-aware**. Running sessions are never killed. When the
slots are already full, the first ticket waits for the shortest-lived
running follow-up session to end. The yield only stops new follow-ups from
starting.

## Behaviour

- **Approved and legacy maps** (ticket priority): `free` is unchanged.
- **Want record.** Only a runnable ticket map, meaning an approved or
  legacy one (`model.rs` runnable rules), records demand. On any other
  status, `--ready` deletes the map's record and warns. With `--ready <n>`:
  - when `n > 0`, the call writes `{slug, ready, refreshed}`. `ready` is
    the whole unclaimed ready count, not only what `free` could not cover.
    A slot the ticket driver has seen but not yet claimed stays reserved
    until the claim lands. That way a standing driver reading at the same
    moment cannot take it: over-reserving for one refresh is the safe
    side;
  - when `n = 0`, the call deletes the record.
- **Standing maps** get `free = cap − in_flight − others − max(demand,
  cushion)`, saturating at 0. It is a max, not a sum, because demand
  already implies a live driver.
  - `demand` is the sum of `ready` over the fresh want records of other
    maps.
  - `cushion` is 1 when `cap ≥ 2` and at least one fresh record exists,
    meaning a ticket driver is live with ready work. Otherwise it is 0.
  - No repository is scanned. A ready ticket that nobody drives holds
    nothing.

  With no live ticket driver, follow-ups use the whole host. At cap 1, or
  in fallback (no slots), only `demand` counts.
- **Freshness.** A record is fresh when it was refreshed within 5 min,
  which pairs with the drive loop's 2-minute recheck:
  - A record that does not parse is judged by its file mtime under the
    same window. It never blocks for good.
  - A `refreshed` more than 60 s in the future is treated as unparseable.

## Phases

### Phase 1: demand in the capacity judgement and command

- `crates/relais/src/programme/capacity.rs`:
  - Add `Priority { Ticket, Standing }`. `judge` takes the priority and a
    `Demand { ready, cushion, from: Vec<String> }`.
  - Update every caller (found with findReferences) and the existing JSON
    assertions.
  - The JSON gains `priority`, `demand`, `cushion` and `yielded_to`. They
    are always serialised and live on `Capacity`, so the fallback (with no
    pool) carries them too.
  - Unit tests:
    - a ticket map's answer ignores demand;
    - standing, cap 4: demand 2 with cushion 1 → `free = 2 − in_flight −
      others` (a max, not a sum);
    - standing with no demand and no cushion → today's answer;
    - standing with cap 2 and cushion 1 → 1;
    - standing at cap 1, or in fallback, with cushion only → today's
      answer; with demand → 0.
- New `crates/relais/src/programme/wants.rs`, registered in
  `crates/relais/src/programme/mod.rs`:
  - The module provides `write`, `clear` and `fresh(except_key, now)` over
    `programme-wants/` under the claim store's state dir (`claim_store()`,
    `crates/relais/src/cli/programme.rs:901`).
  - File names reuse the claim files' key encoding, so they are safe as
    file names.
  - Writes go to `.<key>.json.<pid>.tmp` in the same directory, which is
    created 0700, and then a rename puts the record in place.
  - `fresh` skips names that do not end in `.json`, and treats a missing
    directory as empty.
  - `clear` of a missing record succeeds.
  - Unit tests:
    - corrupt and young → counted;
    - corrupt and old → ignored;
    - future-dated → treated as unparseable;
    - refreshed 4 min ago → fresh;
    - refreshed 6 min ago → ignored;
    - the map's own key → excluded.
- `crates/relais/src/cli/programme/capacity.rs` and the clap definition:
  - Add `--ready <n>`. Its help says it records the map's unclaimed ready
    count, which makes it the command's only write.
  - Update the module doc, which says the command writes nothing.
  - On a standing map, `--ready` is accepted and ignored.
  - A failed write or clear warns on stderr. The answer still prints and
    the command exits 0.
  - A corrupt record warns in every format, `--json` included: `relais:
    warning: <path>: unreadable want record; delete it with: rm <path>`.
  - `explain` adds separate stderr lines in both branches: `relais: <n>
    left for ticket demand (<slugs>)` and `relais: 1 slot cushion for
    ready tickets`. It shows at most 3 slugs, then `+N more`.
- Integration tests in `crates/relais/tests/programme_capacity.rs`, with
  the state dir set to a temp dir:
  - A ticket map with `--ready 3` at free 4 writes `ready: 3`. The
    standing map then shows `demand: 3`, `yielded_to: [slug]` and `free:
    1`, so the two drivers cannot both claim the same slots.
  - A proposed or abandoned map with `--ready 2` writes nothing and warns.
  - Every map status (`model.rs` runnable rules) is covered as either a
    writer or not.
  - `--ready 0` deletes the record.
  - A read-only want directory still exits 0.

### Phase 2: the drive loop passes its ready count

- `claude-plugin/skills/programme/SKILL.md`:
  - Drive step 2 passes `--ready <n>` on every capacity call. `n` is the
    kept frontier count, less the tickets this round has claimed.
  - After its claims, the drive calls capacity again with what is still
    unclaimed, so a launched ticket stops being counted as demand.
  - While unclaimed ready work remains, the drive repeats that call every
    2 minutes, even while its launched sessions run, and past today's
    30-minute wait cap. A live driver's record therefore never ages out.
  - If the installed relais rejects the flag, the call is retried without
    it.
  - Drive step 2 reads `yielded_to` from `--json`. The waiting line is
    `waiting: <n> ready, 0 slots free (leaving slots to <slugs>)`.
  - The drive's end runs `capacity --ready 0`, so its demand clears at
    once.
  - One sentence: a standing map leaves slots for waiting ticket demand,
    and keeps at least one slot free while a ticket driver is live.
- A test in `crates/relais/tests` pins that Drive step 2 names `--ready`.
- `.adr/`: one relais ADR, "A standing map leaves slots to ticket demand":
  - It narrows ADR-0095's clause, "claims every ready ticket it can start
    now", for standing maps.
  - It records the accepted costs: follow-ups idle while tickets wait,
    and one cushion slot while a ticket driver is live.
  - Amending ADR-0095 is filed as a decisions inbox line before the PR
    merges, and the PR links it.

## Non-goals

- Preempting or killing running follow-up sessions.
- A cluster pool, or priorities between approved programmes.
- A registry of live drivers. The want record's freshness stands in for
  one.

## Code review

- relais: backend, lang:rust, unix, tui, architect (po left out: the person chose the policy, no flow added)

## Verification

- In the task worktree, run `cargo test -p relais capacity wants` and
  `programme_capacity`, then the greengate pre-push gates.
- Fixture check through the built binary, with the state dir in a temp
  dir. It runs the integration cases above by hand and reads each
  JSON.
- After the release:
  - `relais programme capacity --dir docs/programmes/follow-ups --json`
    shows `priority: "standing"` and a `cushion` that matches whether a
    ticket driver is live.
  - A `task` ticket in `docs/programmes/follow-ups/` comes due 7 days after
    the release. It compares the ticket drivers' wait (first `free: 0` to
    first claim) with the 30 min recheck cap, and the hours follow-ups
    spent yielding.

## Landing

1. Work in a worktree from `origin/main` (worktree-task), with this plan as
   the first commit.
2. Open one PR and merge it on green (merge-when-green).
3. Cut a minor release (`tag-release`): the change adds a flag and JSON
   fields.
4. Run the live check, and file the due ticket in
   `docs/programmes/follow-ups/`.

<!-- panel: repos=relais adds=contract reviewers=backend,lang:rust,architect,po,tui,unix,codex body-sha=1d13f9aec19d -->

## Verification record

All on the task branch before the push (2026-12-06):

Test suites (listings, not checks): `cargo test -p relais --lib -- wants capacity`, `--test programme_capacity`, `--test it programme_skill` and the install pin all pass, and clippy is clean, after the review fixes.

| Check | Input | Expected | Actual |
|---|---|---|---|
| fixture, no demand | standing map, cap 4, no record | free 4, demand 0, cushion 0 | free 4, demand 0, cushion 0, `priority: "standing"` |
| fixture, demand | tickets `--ready 3`, then standing | record `ready: 3`; standing free 1, demand 3, cushion 1, `yielded_to: ["tickets"]` | record `ready: 3`; standing free 1, demand 3, cushion 1, `yielded_to: ["tickets"]` |
| fixture, max not sum | tickets `--ready 1`, then standing | free 3 | free 3 |
| fixture, standing `--ready` | `--ready 2` on follow-ups | warning, nothing written | `is standing and records no demand; omit --ready`, record unchanged |
| fixture, not runnable | proposed map `--ready 2` | warning, nothing written | `has status proposed, so it records no demand`, no record |
| fixture, clear | tickets `--ready 0` | record deleted | directory empty |
| fixture, corrupt young | `{broken` record beside a `ready: 1` record | warning with a quoted `rm`, counts 1, also with `--json` | demand 2 (1 + 1), warning on stderr |
| fixture, corrupt alone | `{broken` record, want directory otherwise empty | demand 1, free 3 | demand 1, free 3, `yielded_to: ["zz-corrupt"]` |
| fixture, record format | the written record | versioned, name per key | `{"v":1,"slug":"tickets",…}` in `aa91602f41a3.tickets.json` |

The live check and the 7-day measurement come after the release (the due ticket in `docs/programmes/follow-ups/`).

## Decision log

- 2026-12-06: the want records are flat files named `<repo_key>.<slug>.json`, each byte outside `[A-Za-z0-9_-]` written `%XX` so two keys never share a file (review: backend, architect, rust), not the claim store's `<repo_key>/<slug>` directories. Records carry `v: 1`.
- 2026-12-06: on a standing map `--ready` is ignored with a warning and keeps no record of its own (Phase 1), where Behaviour's "any other status deletes" reads wider; the code follows Phase 1. A proposed, abandoned, done or invalid map warns and deletes its record.
- 2026-12-06: Phase 2's "every capacity call" means a ticket map's drive; a standing map passes no `--ready` (SKILL step 2 says so).
- 2026-12-06: the cushion is derived inside `judge` from a live driver (`Demand` carries `ready` and `from` only), so one place owns the rule.
- 2026-12-06: the drive clears its demand at step 7 only; a clear (step 6) keeps the record, since the next driver refreshes it at once.
- 2026-12-06: `cli/mod.rs` carries two `holds-until: 2027-01-06` size waivers (the file's 30-day growth and `dispatch`'s length were over the limits before this change).
- 2026-12-06: the ADR-0095 amendment is filed in the decisions inbox.
- 2026-12-06: the release note lives in `changes/standing-yields-ticket-demand.md` (the changelog gate refuses edits under `## Unreleased`).

## Outcome

Phases 1 and 2 implemented in one commit (Phase 1 by relais run run-661f041c45545-127ba, accepted; the standing-map warning, the temporary sweep and Phase 2 by hand). ADR-0017 records the decision.

## Implementation review

- implementation-review (opus): round 1 approve-with-changes, Delta approve-with-changes (low: the table and Phase 2 wording, fixed here; the silent root skip in the read-only test kept deliberate, its comment says why); round 1 fixed the flag argument (blocking: `record_want` split from `refuse_want`), the standing `--ready` test, the verification rows and the comment; 93k, 59 s.
- backend, architect (sonnet): approve at Delta; lang:rust approve-with-changes at Delta (low: error strings, per-byte format, deliberate). Round 1 fixed the name collision, the record version, the cushion's single owner, `Demand` by value, the root-safe test, the crash note. Deliberate: `fresh` fails open on a listing error (a warning says so).
- unix, tui (sonnet): approve at Delta. Round 1 approve-with-changes; fixed the wording (`slots left`, `omit --ready`, the status named, a quoted `rm`), the help text and the skill's warning line. Deliberate: a failed write exits 0 with a warning, no JSON field (the plan's choice; the skill reports it).
