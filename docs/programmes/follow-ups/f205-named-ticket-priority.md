+++
type = "task"
mode = "afk"
status = "open"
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
