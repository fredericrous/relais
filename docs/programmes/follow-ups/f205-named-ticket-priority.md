+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A named ticket starts first at the next free slot

## Question

On 2026-12-16 the person asked for three tickets to run now: relais f200,
homelab t111 and greengate f67. The tick could not do it:

- `relais programme drive` takes a map, not a ticket. When a slot frees, it
  starts whichever tickets are ready first. Its dry-run would have started
  homelab t101 and t102, and greengate f65 and f66, instead.
- Standing maps give way to approved ones (`capacity` reads
  `priority: standing`).

So the session claimed and launched t111 and f200 by hand, past the host cap
of 3. The person wants the order decided by the tick, and decided these
three points together (2026-12-16):

1. **Where it lives: a local queue.** A command such as
   `relais programme bump <repo>:<slug>/<id>` writes the ticket to a queue
   in relais's state directory. No front matter, no PR. It is per node.
2. **A full host: next free slot.** A bumped ticket waits for a slot, then
   goes first, ahead of approved programmes too. It never runs past the cap
   and never starts under the disk floor.
3. **Who: the person and agents.** An agent may bump a ticket that unblocks
   others, for example t111, which five held happier tickets wait on. The
   queue journals who bumped it and why.

How is it built? Open points:

- the command's shape, and `unbump` and list;
- how the queue entries are kept in order;
- what a bump of a held, blocked, closed or unknown ticket does;
- how a bumped ticket in another repository's map reaches that map's drive
  lock;
- how `capacity` and `frontier` show the queue.

## Look at

- `relais programme drive`, `frontier` and `capacity` (the `priority`,
  `demand` and `yielded_to` fields), and how a pass orders ready tickets
  across maps.
- The launch records in `~/.local/state/relais/launches/` for
  `d95136f3` (t111) and `1e257d00` (f200): the hand launches this replaces.

## Answer looks like

- `relais programme bump <repo>:<slug>/<id>` exists. A test with a full
  host shows the bumped ticket starts at the next free slot, before every
  other ready ticket, approved maps included.
- A bump never starts anything over the cap or under the disk floor.
- `events.jsonl` records each bump with who made it and why, and the
  ticket's launch.

## Resolution

gist: `relais programme bump|unbump|bumps` keep a local arrival-ordered queue; the tick's drive starts a bumped ready ticket first at the next free slot, ahead of approved maps, never over the cap, the worktree budget or the disk floor.

1. **Shape.** `relais programme bump <repo>:<slug>/<id> --why <text> [--by <who>]`,
   `unbump <key>` and `bumps [--json]`. The queue is a directory of one JSON file per
   entry under `<state>/programme-bumps/`, named by arrival, written whole and
   hard-linked into place. A repeat bump keeps its place; racing bumps dedupe on read.
2. **Held, blocked, closed, unknown.** A closed, out-of-scope or unknown ticket is
   refused (exit 1); a blocked one is queued with a warning naming its blockers and
   starts once ready; a map that is not approved or standing queues with a warning.
   A bump never overrides a due date. A pass drops entries whose ticket is no longer
   open and journals `ticket_unbumped`.
3. **Cross-repository.** The queue is global; each map's pass, under its own drive
   lock, reads only its own entries and removes them on launch, so no lock is shared.
   `eligible` orders a map with a ready bumped ticket before every other map, oldest
   bump first.
4. **Capacity.** `capacity --bumped` answers as a ticket map (a standing map yields no
   slot to demand and records none); the bump phase takes `min(free, bumped ready,
   worktree budget)`, after the disk-floor return. `frontier` marks `[bumped]`.
5. **Journal.** `events.jsonl` gets `ticket_bumped`, `ticket_unbumped`,
   `ticket_bump_launched` (by, why, free, take) and `ticket_bump_failed`; the notifier
   counts them without paging.
6. Plan: `docs/plans/2026-12-17-named-ticket-priority.md`.

Follow-ups, not done here:

- a decision record for the bump queue: ADR-0105 (tick order) and ADR-0017 (standing
  yield) are not amended;
- `programme drive --dry-run` against a real remote was not run (covered by drive
  tests); the weekly measure of bump-to-launch latency and stale entries;
- `ticket_bump_failed` is journalled once per tick for a persistent failure;
  `parse_file` and `unreadable()` hide the cause of a skipped file; `state_of` has no
  Unknown/Gone unit test;
- a hand `programme drive <slug>` can still take a slot before a bumped ticket of
  another map (only the tick's order is bumped-first).
