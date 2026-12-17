---
status: active
branch: prog/follow-ups/f205-named-ticket-priority
repos: [relais]
ticket: relais:follow-ups/f205-named-ticket-priority
plan-id: p-01MA1PYC684B3H1C62T98XFC8Z
---
# A named ticket starts first at the next free slot

## Review panel

none — approve if a global arrival-ordered queue, read per map by its own pass, is the bet.
📍 relais · 1 PR · next: the queue module. Panel: architect, backend, rust, po, tui, unix (sonnet-5-5).
**Changed by review:** repeat/racing bumps dedupe; stale entries pruned; capacity bump phase and exit codes specified.
**Verdicts:** 6 approve-with-changes, round 2 on backend, rust, architect: no blockers; mediums carried into implementation.

## Goal

The person decided (2026-12-16): a local, per-node queue of named tickets; a
bumped ticket waits for a free slot and then goes first, ahead of approved
programmes; the person and agents may bump, and the queue journals who and why.
The tick, not a hand launch past the cap, orders the work.

## Steps

1. `crates/greenlift-programme/src/programme/bumps.rs`: a queue under
   `<state>/programme-bumps/`, one file per entry named
   `<at-ms:016>-<key>.json`, `key` = `<repo>:<slug>/<id>` with every byte outside
   `[A-Za-z0-9_-]` percent-encoded (injective; the real key is the `ticket` field of
   the JSON, `{ticket, by, why, at_ms}`, and the file name is internal). A bump
   first scans for the key: a repeat is a no-op (the first entry keeps its place, no
   event). Two concurrent bumps can both pass the scan, so readers dedupe by `ticket` (lowest file name wins) and a pass deletes the later duplicate. A new entry is written to a same-directory temp file, then hard-linked to
   its final name (fails if it exists) and the temp removed, so a signal leaves no
   partial entry; readers skip temp and unparsable files. Order = file-name order
   (arrival); removal is a file delete.
2. `crates/relais/src/cli/programme/bump.rs` + `crates/relais/src/cli/mod.rs`:
   `relais programme bump <repo>:<slug>/<id> --why <text> [--by <who>]`, `unbump
   <key>` and `bumps [--json]`. Data on stdout, warnings and refusals on stderr;
   no verb prompts. `--by` resolves flag, then `agent:$CLAUDE_CODE_SESSION_ID`, then
   `person`; `--why` is required, non-blank, at most 1 KiB (an `events.jsonl` line
   stays under PIPE_BUF). `bump` resolves `<repo>` under the root, loads the map and
   the ticket. Exit codes (listed in `--help`): 0 queued or already queued
   (`already queued at position N`); 2 usage (bad key, missing/blank/long `--why`);
   1 unknown ticket (points at `relais programme frontier <repo>:<slug>`), a closed
   or out-of-scope ticket, an `unbump` of a key not queued (`not queued: <key>; see
   relais programme bumps`). A blocked ticket is queued with a stderr warning naming
   the blockers (it starts once ready); a map that is not approved/standing is
   queued with a warning (only an eligible map acts on a bump). Output: `bumped <key>
   (position N, by X)`. `bumps` prints a table (position, key, by, why truncated to 80
   columns, age, state: ready / blocked / closed / map-not-eligible), `no bumps
   queued` when empty, and `--json` full records; text shows `agent:<8 chars>`, JSON
   the full id. No colour. Each bump and unbump appends `ticket_bumped` /
   `ticket_unbumped` (`by`, `why`) to `orchestrator/events.jsonl` with
   `orchestrator::append_json` (one `O_APPEND` write); the notifier counts unknown
   kinds already, a test pins that.
3. `crates/relais/src/cli/programme/drive.rs`: `read_frontier` moves the map's
   bumped ready tickets to the front (queue order) and drops entries of this map
   whose ticket is closed or gone, appending `ticket_unbumped` with reason `closed`.
   `start_ready` first runs a bump phase: `programme capacity --bumped` answers as a
   ticket map (a standing map does not yield to demand and records no want, also in
   `--dry-run`), `take = min(free, bumped ready, worktree budget allowed)`, so never
   over the cap. The disk-floor return at the head of `pass` stays first, so
   nothing starts under the floor. The normal phase runs on the rest, with `admissible`
   recomputed without the launched bumped tickets and its demand re-record using
   `admissible - launched` (bump launches included). A launched bumped ticket's entry
   is removed and `ticket_bump_launched` (`by`, `why`, ticket) is appended; the drive
   text says `starting bumped <key>`. A launch that fails leaves the entry and
   releases its claim, and the normal phase still runs.
4. `eligible` sorts a map holding a ready bumped ticket before every other map
   (before the overdue key too), bumped maps among themselves by their oldest
   entry's file name. The queue is global and each map's pass, under its own drive
   lock, reads only its own entries, so a bump in another repository's map needs no
   cross-lock write; that map's pass removes the entry.
5. `crates/relais/src/cli/programme/capacity.rs` and
   `crates/greenlift-programme/src/programme/capacity.rs`: `capacity --bumped`; the
   `frontier` text marks `[bumped]` and `--json` rows gain `bumped: true`.
6. Tests: queue (order, idempotent repeat 1 ms apart, unbump, partial file skipped, two racing bumps of one key leave one live entry);
   CLI exit codes and messages; a `greenlift-programme` capacity test that a standing
   map with `--bumped` gets its free slots and writes no want; drive tests with a
   full host (free 0 → nothing launched, entry kept), free 1 with an earlier-ready
   ticket (the bumped one launches first, in a standing map too, entry removed,
   `ticket_bump_launched` in `events.jsonl` with `by` and `why`), two bumped maps
   ordered by arrival, disk floor → nothing, a closed ticket's entry pruned.

## Verification

- Free 0, bump T: `drive` starts 0 tickets and `bumps` still lists T. Free 1 with an
  earlier-ready U: `drive` starts T, not U; `bumps` no longer lists T and
  `events.jsonl` holds `ticket_bumped` and `ticket_bump_launched` with `by` and `why`.
  Two bumps of T: one entry.
- `cargo test -p greenlift-programme bumps` and `cargo test -p relais` bump/drive
  tests cover the same cases.
- A piloted run: `relais programme bump` on a fixture map, then `programme drive
  --dry-run` lists the bumped ticket first; `bumps` lists it.

## After release

- Measure: bump-to-launch latency (`ticket_bumped` to `ticket_bump_launched`) and the
  count of entries older than 24 h. Roll back if a launch happens with free = 0.
- Volume: about 10 files, one `read_dir` per map per tick.

## Non-goals

- No front matter, no PR, no cross-node queue; no `programme drive <ticket>` verb.
- A bump never raises the cap, the disk floor or the worktree budget.

## Code review

- relais: backend, lang:rust (unix, tui left out: one new subcommand family, no output redesign; architect left out: no consumed contract changes)


<!-- panel: repos=relais reviewers=architect,backend,lang:rust,po,tui,unix body-sha=7f50a48e96fe -->
