+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A ready ticket starts within about two minutes, whatever the number of maps

## Question

Asked by the person on 2026-12-17 ("I see a lot of fetching but no tickets
being worked on. why"). One `relais programme tick` walks every approved or
standing map in turn, and before each pass it fetches that map's
repository. With 66 maps on this Mac, one round takes about 20 minutes, so
a ticket that becomes ready just after its map's turn waits a whole round,
and so does every dead session's event.

Measured on 2026-12-17, tick loop in a herdr pane, relais 0.114.0:

- the tick started at 00:44:54 UTC and wrote its first pass line at
  00:50:05, five minutes later;
- it then wrote 33 pass lines in 9 min 34 s (00:50:05 to 00:59:39), about
  17 s a map, all `launched=0`, and was stopped at 00:59:48 with about half
  of the 66 maps passed;
- the same repository was fetched once per map: `decisions` nine times in a
  row, `homelab` three times;
- `relais-modularise` had a ticket ready and four dead sessions to judge the
  whole time; a hand `relais programme drive relais-modularise` launched it
  at once.

What makes a round short: fetch each repository once per tick (or on a
timer, not per map), skip the fetch and the frontier for a map with nothing
ready and no ended launch, pass maps in parallel under their own drive
locks, or order maps so the ones with ready tickets or ended launches come
first. Pick from a profile of one real round, not from this list.

## Look at

- One full round, profiled: the time per map split into fetch, frontier,
  capacity, launch and event runs. `<state>/drive/<key>-<slug>/pass.log`
  has a line per pass; the pane prints a `fetching <repo>` line per fetch.
- Where the tick walks the maps and where a pass fetches:
  `crates/relais/src/cli/programme.rs` (the `fetching … (--no-fetch skips)`
  line, about line 875) and `crates/greenlift-programme/src/programme/`.
- The five minutes before the first pass line of a tick: what runs there.
- [t51](t51-frontier-no-fetch-hangs-agents-many-nodes.md): a frontier call
  that hung for 75 minutes stalled the whole round; a parallel or
  time-boxed pass would also bound that.
- [t42](t42-tick-cleans-worktrees-and-guards-disk.md): the tick's other
  per-round work (reap, disk floor), which must keep running once a round.

## Answer looks like

- A merged change with a test: on a fixture of many maps over few
  repositories, a tick fetches each repository at most once, and a map with
  a ready ticket is not delayed by the maps before it.
- A Resolution with the profile of one round before and after on this Mac
  (maps, round time, time to the first launch), and the time from "ticket
  ready" to "launched" for one real ticket. Target: a round under two
  minutes at 66 maps, or the reason it cannot be and the number reached.
- The drive lock, the judgement-run caps (3 a pass, 60 a day per
  programme), the capacity read and the spend ceiling hold as before.

## Resolution

gist: a drive over every map fetches each repository once, up front; the round is still about 13 minutes, so the 2-minute target is not met.

Change: `targets` in `crates/relais/src/cli/programme/drive.rs` fetches the
sorted, deduplicated repositories that hold programmes once through
`fetch_all` (8 at a time, each bounded), before the maps are read and ordered;
`drive_with` hands every pass `fetch: pass_fetch(args.slug, args.fetch)`, so no pass
fetches again. A named slug keeps its one fetch (traced: 1 `git fetch`).
Drive lock, judgement caps, capacity read, spend ceiling and the t42 reap are
untouched. Test: `pass_fetch` over its four inputs.

Profile on this Mac, 2026-12-17, debug binary, load average about 23, 62 map
directories, `drive --all --dry-run`:

- Before (ticket measurement, relais 0.114.0): one fetch per map, about 17 s a
  map, a round of about 20 minutes, the first pass line after 5 minutes.
- After (the path the tick runs is `drive --all`; 62 map directories over 16
  repositories with programmes): a trace of the first 90 s shows 16 `git
  fetch`, one per repository, instead of one per map. The time to the first
  pass line was not measured separately: the 13 min figure is the whole round.
  A pass late in a round reads refs fetched at its start, up to the round's
  length old. `programme list` (discovery plus the fetch of all
  repositories) is 19.8 s with the fetch and 12.2 s without, so the fetch is
  about 8 s a round now. The whole dry-run round took 13 min 22 s.
- One pass of the `fleet-orchestrator` map alone is 13.4 s, of which
  `frontier` is 1.6 s and `capacity` 0.03 s; its trace holds about 240 git
  commands (76 `rev-list`, 75 `log`, 36 `rev-parse`, 8 `merge-tree`).

So the fetch was the smaller part: per-map pass reads (about 12 s a map under
this load) now dominate, and the round stays near 13 minutes, not under 2.
Not reached; the remaining cost needs a pass that skips the branch and
worktree reads for a map with nothing ready and no ended launch, or passes in
parallel under their own locks (with the capacity read made safe for it). Both
change pass logic and are filed as a follow-up. Time from "ticket ready" to
"launched" for one real ticket was not measured: no ticket became ready during
the session.
