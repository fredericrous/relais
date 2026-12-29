# Changelog

What an upgrader gets, in sentences. Each [GitHub
release](https://github.com/fredericrous/relais/releases) carries the
mechanical pull-request list too, generated; this file is the part a human
wrote, and the release workflow refuses to tag a version whose section is
missing here.

## Unreleased

## v0.129.0

The stranded pass finishes one green PR of a repository at a time. It used to rebase each in turn, so a merge or a rebase put the others behind again and almost none merged; now it keeps the same PR from its rebase to its merge, holds its turn in the merge line (`refs/merge-turn/<base>`) and lists the others as `left for a later pass: finishing #<n>`. A PR whose changes another open PR already holds is listed as "in another PR" (`contained` in `--json`) and is not rebased. `--json` gains the outcome `queued` and an `outcome_detail` on `deferred`.

Under a task grant (`shared_state = "external"` and `GREENLIFT_TASK_SCOPE` set),
ticket holds, coordinator seats and unmanaged spend booking are now held as
`task:<scope>`, and greenlift never releases the ticket hold: the launcher or the
TTL ends it. Without the variable nothing changes.

A fold that is run again, after `HELD wait` or a failed run, now finishes the pull request the earlier run opened instead of opening a second one. Every fold of a ticket uses the branch `prog/<slug>/<id>-<session8>-fold`, looks for its pull request and worktree before it edits, and is given what the earlier run answered.

With a shared primary, a tick whose running session finds its ticket's row
naming another node's session now gives its lease back. It used to extend that
lease on every pass, which kept the other session from renewing.

With a shared primary, a tick whose session lost its ticket to another node no
longer claims and gives back that row on each later pass. The other node's
session could renew in that moment and be told `lease lost` once.

`lease lost <slug> <id>` now says `the row names <session>` instead of `held by <session>`: the session it names may be one another node launched that holds no lease, so `greenlift programme holders` can list nothing for the ticket.

`greenlift migrate` no longer refuses a `~/.local/state/greenlift` that a greenlift command made before the migration, when it holds only empty drive locks that no run holds and a ledger with no row beyond its schema. It renames that directory to the first free `~/.local/state/greenlift.before-migrate[-n]`, says so in a `set aside` line (`would set aside` on `--dry-run`), then moves relais's state as before; `--revert` keeps the set-aside copy. A lock a run still holds, an unreadable directory or ledger, or anything else in the directory is still refused, with nothing moved.

## v0.128.0

A `relais programme drive --all` round takes a third of the time it did: repositories are ordered side by side, the capacity of the maps and the CI reads of `main` are asked several at once, `main`'s CI verdict is read once a round, and git is asked fewer times. The lines a round prints, and their order, are the same.

A ticket hand-over that the shared primary does not answer within 5 s no longer leaves a row naming a session that never ran. `programme launch` stops the call, withdraws what it may already have sent and prints one `was abandoned` warning; when the primary answers neither, the warning says the row may still name the session until this node starts the ticket again.

`greenlift orchestrator start --help` now says what `--ceiling-micros` does: on a shared primary, raising the ceiling resets every node's budget step, this node's at once and each other node's at its next tick. A node on subscription spend resets only for a raise made without `--every-day`, and a node on its own state is unaffected by another node's raise.

`greenlift orchestrator start --help` says that a tick already running on the node may still use the old ceiling once after `--every-day` changes it, and that the next tick corrects the budget step.

A run refused because the task grant's budget on the shared primary does not cover
its reservation now says so, and tells you to ask the primary's operator to
register the grant again with a larger budget, or to wait for open reservations to
settle. A run-budget refusal now gives one remedy: raise `per_run_micros` and
start a new run, or wait for outstanding reservations to settle.
After upgrading, run `greenlift coordinator stop`: a coordinator started by the
older version keeps sending the old texts.

When a grant's budget is used up, what a running dispatch spent is booked to the shared counter at the next reconcile tick. Before, the settle was refused for as long as the dispatch kept its seat, so the counter read short until then.

`greenlift programme holders` can show live decision grants, as rows of kind `decision`. Upgrade every node before a primary reports one: an older greenlift cannot decode the kind.
A primary that does not yet list decision grants shows none even with `complete: true`, so an absent `decision` row does not prove that no grant is held.
For implementers of the shared state: the new `ResourceId::Decision` and `HoldKind::Decision` variants break exhaustive matches, and `conformance::a_primary_lists_decision_grants` checks the listing.

The drive no longer starts a `finish` run on a branch a session holds. It reads `greenbelay board` when it reserves the run's place and again before the start, and starts the run only when the branch's owner is gone; a live or unknown owner leaves the event pending, takes no place and is said once a day. The run claims the branch with `greenbelay owner claim` before any work and ends with `HELD wait` when it cannot.

## v0.127.0

A ticket can now be held on another ticket, in any repository under the root, with `held_on = ["<repo>:<slug>/<id>"]`: it becomes ready by itself on the pass after that ticket closes. Every hold now has a review-by day (`held_until`, else 7 days after the hold was committed). Past it, or at once for a `held: person: …` reason, the ticket stands as needing a decision instead of staying held in silence. `frontier` and `show` name the file to edit, and the drive pages it once with its reason and its branch's unmerged work.

A bumped ticket that is ready and does not start now says why: `bump waits <id>: <reason>` in the map's `pass.log`, one `ticket_bump_waiting` line in `events.jsonl` per bump and reason, and a `waits:` line (JSON field `waits`) under its row in `greenlift programme bumps`. One the worktree budget has refused for 6 hours writes `ticket_bump_stuck`, which is paged once with `greenlift programme reap --all --dry-run`. The start order does not change.

The git calls of the main-red check are now time-limited: 30 s each, and 300 s for all of one pass's reads. When git does not say whether a repair ticket exists, that is no longer read as "no repair ticket": the pass says `repair not filed (...)`, keeps the tickets held back and looks again on the next pass. An `origin` that cannot be read still holds nothing back, as with a CI that cannot be read.

Nodes that share a primary (`shared_state = "external"`) now have one kill switch and one daily spend ceiling: `greenlift orchestrator stop` or `start` on one node acts on all of them, and the ceiling is judged on the sum of their day spends. `start --ceiling-micros <n> --every-day` sets the ceiling for every node and day. A node that cannot reach the primary starts nothing and says `shared switch unread`. On `shared_state = "local"` nothing changes.

`greenlift migrate` now also moves the greenbelay state that carries relais's name: the ticket-owner records (`owner-records:<dir>`, a symlink left behind) and the `denyAgents` globs in the global git config and every file it includes (`deny-agents:<file>`). Both revert, an old name that comes back is refused with the command that fixes it, and `doctor` names each leftover. A move that does not end with its symlink now fails instead of passing. The closing list says `chezmoi update`.

Two nodes that share a primary (`shared_state = "external"`) now start each ready ticket once: a ticket is claimed, handed to its session and released on the primary, keyed by the map repository's `origin`; a cluster host starts tickets in the cluster only, and a Mac leaves a ticket to a peer with a free seat (`left <id> to <node>`). A primary that does not answer stops starts, resumes and folds, and `drive` exits 3. A node on `shared_state = "local"`, the default, behaves as before.

The git reads that order a `drive --all` round now have a deadline: each repository is read on its own budget, at most a third of the 300 s wall (`GREENLIFT_DRIVE_READS_WALL_SECS`). Past it the round drives the maps it read, says what it did not read on one `timed out after` line per repository, and exits 1.

The programme map is easier to read. Nodes now share out the pane's width, so names are much less cut, and each ticket sits on its blocker's row, with a blank row between chains. The live map hides closed work far from open tickets (`c` shows it, and the header counts what is hidden), centres the graph, and colours working tickets green. Arrow keys or `hjkl` move a cursor over the tickets; in a pane of 16 rows or more, a panel names the selected ticket in full with its blockers and what it blocks. The cursor stays where you put it until `f` or five minutes without a key. The minimap row is gone.

A `rearm --held` run in the same second the held launch started is no longer lost: when that launch already has an event, the next `drive` pass reads it as ended before the release, keeps the release and starts the ticket.

The worktree budget now charges a ticket the repositories it builds in. A ticket whose `repos` leave out the map's own repository is gated by the budgets of the repositories it names, and a full one says `skipped <id>: worktree budget (<repo> allows 0); see greenlift programme reap --all --dry-run`. Its launch record keeps their claim keys (`charged`), so their in-flight count includes it and the map's does not. A repository with no measured footprint keeps the ticket charged to the map.

The programme drive now judges a repository's worktree budget once per start walk: every map of the repository uses the newest free-space reading and counts its starts in one shared tally, including tickets of other maps charged to that repository, so a bumped ticket is no longer passed over for a lower-tier ticket of the same repository because two maps read different budgets. A budget that refuses a ticket stays closed for the rest of the walk. A map also publishes no more demand than the walk left its repositories room for.

While the API cannot be reached, `drive` and `tick` now start no Mac ticket session and no event run. A connection error trips a host-wide gate; a DNS and TCP probe, on a wait that doubles from 60 s to 600 s, clears it, and the tickets the network cut off then start first within the `salvage` tier. `GREENLIFT_API_PROBE=host:port` names the target and `off` disables the gate. Reinstall the watcher (`greenlift install --watcher --write`) for the launchd tick to see `GREENLIFT_API_PROBE`.

When a run stops on the work budget, the stop line now says what spent it: the time on checks, workers and review, any other work, and the longest check with its number of tries. The `limit_reached` evidence records the same figures in milliseconds under `spent`. A check or a worker that was still queued when the work budget was already spent now says so, and that the wait was not charged to it.

The warning that a node's daily budget differs from the shared ceiling now prints in lines of at most 80 columns, with the command to change it on its own line.

A SIGINT or SIGTERM while a drive pass reads the stranded branches no longer prints lines that look like faults (`stranded work not taken: ...`, `git stopped in ...`). The pass stops there, ends as skipped (`interrupted`), makes no event and prunes no stranded key. The exit code is 130 or 143, as before.

Every `ticket_held` event now says why: a `reason` (one line, known secret shapes redacted) and a `class` (`dirty`, `budget`, `sudo`, `secret`, `physical`, `push-refused`, `rework` or `other`), which the daily digest counts as `holds by class`. A ticket whose third launch ends held or without a report is bounced: you are paged once with all three reasons, and no drive or event run relaunches it (`programme relaunch` exits 8 with `"stopped":"bounced"`) until you run `greenlift programme rearm <programme> --held --ticket <id>`, or `--rerun`, which also forgives the recorded holds.

On a shared primary, raising the ceiling on one node now returns every node that had downshifted to the step its spend earns against the new figure, at its next tick, instead of keeping the cheaper models until 00:00 UTC. On a subscription node only a raise for today counts (not `--every-day`), and the 5-hour window's step still holds. `orchestrator/budget.json` records that figure as `limit_micros`. On `shared_state = "local"` the step moves as before.

The root watch no longer starts a fresh session for a stuck clear-relay whose cleared session is still the person's live, attached one: it reads the `successor` id that clear-relay 0.5.0 logs (`v: 1` lines only), since a `/clear` gives the live process a new id the log does not name (follow-ups sheer-moth). A failure line of a log version it does not read is not relayed, and the tick says so once.

## v0.126.2

The repository is now `greenharness/greenlift` (GitHub redirects the old URL), the installers and the release pipeline use it, and the Homebrew formula is `greenlift`: `brew install fredericrous/tap/greenlift` installs `greenlift` and a copy named `relais`. The formula conflicts with the old `relais` formula: stop relais (`relais orchestrator stop`), `brew uninstall relais`, `brew install fredericrous/tap/greenlift`, then `greenlift migrate --dry-run`, `greenlift migrate` and `greenlift install`. If relais still holds the state, `GREENLIFT_STATE_DIR="$HOME/.local/state/relais" greenlift orchestrator stop` stops it, and `greenlift migrate` now prints that command. A hook run before `greenlift migrate` no longer creates `~/.local/state/greenlift`, which made `migrate` refuse.

## v0.126.1

The first published greenlift release: v0.126.0 was tagged and never published, because the Windows build of the test suite did not compile (the `migrate` tests use Unix-only helpers; they now run on Unix only). Everything listed under v0.126.0 ships here.

## v0.126.0

A probe that a drive pass or a reap ends at its wall, or on a signal, no longer leaves a `git` process running: relais now runs it in a session of its own and ends every process of that session (each `git` is asked first, so that it removes its lock files, and killed 500 ms later), while a ticket session that was launched keeps running. If something is still left after 2 s, the timeout error names its pids.

`relais programme launch` and `relaunch` now wait up to 60 seconds when a removal or another start is using the same repository, instead of starting nothing right away, so several tickets of one repository can be launched at the same moment. A pause, an approval that hands the map to the tick, a closed ticket or the kill switch set during the wait still starts nothing, and Ctrl-C ends the wait at once.

A drive round takes about a third less time and makes well under half the git calls (34 maps: 622 s and 6149 calls before, 427 s and 2582 after). A pass reads its launches and its frontier in its own process from the programme it loaded, where it ran `relais programme launches` and `frontier` and loaded the map again in each, and git reads that name objects by id are asked once per drive. A signal still ends those reads at once, a panic while one map is prepared fails that map alone, and a note on local work set aside is printed once per pass.

relais is now greenlift: the binary, the crate, every `RELAIS_*` variable (now `GREENLIFT_*`, and the old ones are not read), `~/.config/greenlift` and `~/.local/state/greenlift`, `refs/greenlift/*`, the plugin `greenlift@greenlift-local`, the `mcp__greenlift__*` tools and the `greenlift:begin`/`end` markers. A machine that ran relais moves once with `greenlift migrate` (journalled, refused with what to fix while relais is at work, `--revert [<step>...]` undoes it by name), before any other greenlift command; `doctor` says what is left. `greenlift install` replaces what relais installed: its `relais hook` entries, its marked blocks and its plugin. A repository's `relais.toml` is still read when it has no `greenlift.toml`. The release archives are `greenlift-<version>-<target>`; the Homebrew tap is not updated until the formula moves.

## v0.125.0

The git reads a drive pass makes itself now share 300 s for each map (`RELAIS_DRIVE_READS_WALL_SECS` sets 1 to 86400), where only each call was bounded. A map whose reads run past it fails with `programme git reads: timed out` and the command to time them by hand, `drive` exits 1, and the next map runs.

The drive can start a ready ticket in a cluster actor instead of on this machine. Add `[resources] cluster_seats = <n>` and, per repository, `[drive.cluster.<repo>]` with `launcher = "/abs/path"`, `fork = "<owner>/<repo>"` and an optional `resume` command to machine.toml. An eligible ticket then takes a free seat before a place on this machine, also when this machine is full or loaded; a ticket that must stay says `place = "mac"`. The drive merges an actor's pull request itself (`greengate ship`) and folds the ticket as done. An actor that never started sends its ticket back to this machine for the rest of the UTC day. Without these settings nothing changes. An older relais refuses a machine.toml with `[drive.cluster]`, so remove the table before a downgrade.

`relais programme launch --cluster` starts one ticket that way by hand, when a seat is free, `relais programme capacity --no-cluster` skips listing the actors, and `relais programme launches --json` gains `actor`, `cluster` and `unstarted`. Sessions in a cluster actor no longer count against the host session cap.

## v0.124.0

A Ctrl-C or SIGTERM sent to `relais programme tick` or `drive` now ends the read probe it is waiting on at once, so the command exits within a few seconds instead of after up to 300 s; the map that was cut is reported as `skipped: interrupted`, not as failed. A claim, a launch and a release still run to their end before the command exits.

A `relais programme claim`, `release` or launch no longer fails with `the claim lock … stayed held for 2 s` when many sessions claim in one programme at once on a busy host. The 2 s now count only while no claim of the programme gets written, with a limit of 20 s in all; a wait past 2 s says so once on stderr. A claim is also written without waiting for the disk, about 60 ms sooner on macOS.

The shared state now names the rows a fleet of ticks shares (ten new `SharedState` methods, which a closed client must implement), and `relais programme holders` can list an `event` hold; no command uses them yet, and every node must run v0.124.0 before the first event is claimed.

## v0.123.0

`relais programme file-inbox` is a new verb: it files each line of `<git-common-dir>/greenharness/inbox.md` as a ticket, commits them in a `<repo>-wt-file-inbox` worktree, pushes one branch and opens one pull request, and removes a line only after its commit exists. Run it once in each repository that queued lines while the allocator was unreachable; `-n` shows what it would do. It exits 25 when the inbox is only partly filed and 23 when the forge cannot be reached.

An inspect run that changed nothing no longer runs the repository's checks when no criterion reads one: it ends on its report without waiting for a host slot, and its receipt says the checks did not run. Name a `check` criterion, optional or not, to keep them. An inspect run that ends `budget_exhausted` now names the file that holds the worker's report.

The host session cap now holds on every start path. `relais programme relaunch` and a hand `relais programme launch` ask for one of the host's places, as the drive does: with none free, or the load over its limit, they start nothing, exit 3 and say why (`host_full`, `load_high` or `starts_busy`). A ticket whose event run was refused a place goes back to the drive, which starts it when one is free. `relais slots` has a new row, `ticket sessions: 4 of 5 running`.

## v0.122.0

A host slot row of a relais job now names the check: the command's `name`, its amont gate (`clippy`), or the program and its subcommand (`make toolchain`), with `setup: ` before a setup step and `holdout` for a holdout. It used to read `amont@fe8932cf`.

`relais programme stranded` finishes the work gone sessions left: it pushes, opens PRs, reruns cancelled checks, rebases and merges reviewed green PRs, holds with one page what it must not touch, and hands the rest to one model run before a new ticket starts. The tick runs it every 10 minutes; `--dry-run --json` lists.

## v0.121.0

The quiet-run watcher costs far less when nothing happens. A headless `claude -p` session no longer starts one: it starts once a surface attaches, since only a screen reads it. A running watcher reads and parses an entry file only when the file changed, and polls once a second after 2 s without an event instead of every 250 ms. A new run still shows within 1 s, and a run whose process died without saying so still ends within 2 s.

The tick no longer starts dozens of model runs at once. Runs that fold a closed ticket or judge a held one now share one limit for the whole host, the same number as ticket sessions (slot cap + 2), and none starts while the load is too high; a run held back is tried again by the next pass and spends no attempt. The load check also works when no host slot is held, where it used to read `open` at any load.

`relais slots` shows the event model runs alive against their host cap (`event runs: 4 of 5 running`), as the drive counts them.

## v0.120.0

A drive pass no longer starts a ticket released with `relais programme rearm --held` before its `due` date when its `prog/` branch is parked: the release is kept, and the first pass on that date starts it. `drive --dry-run` says `waits until due <date>` for such a ticket.

A `relais programme drive --all` pass, the tick's included, no longer fails a whole programme with `git failed in …: spawn: No such file or directory` when a ticket's worktree is removed while the maps are read: the pass always runs from the main checkout. `reap --all` survives the same removal, prints what its listing skipped and exits 1 when a map was left out for an unread repository or checkout. Also, a map that origin holds but the main checkout's disk lacks is now driven.

A run is no longer refused `native_unpriced` on a model your `[pricing]` table does not name when relais knows its price: runs, `usage import`, `report`, the spend measure and `doctor` now all fall back to the built-in price list, and your own entry still wins for its model. The list adds `claude-sonnet-5-6` and `claude-opus-5-6`. `relais doctor` no longer warns that pricing is unconfigured, only about a model neither list prices.

`relais programme drive --all` puts the ready tickets of every map in one order and gives each free place to the first: work resumed from a branch, bumped, factory lane, approved map, standing map. `lane = "factory"` in the front matter of a map or a ticket asks for the lane; a ticket's value beats its map's. A map left with ready tickets says why they wait, `--json` adds `starts` and `waiting` per map, and `events.jsonl` records `load_shut` and `load_open`. relais 0.119.0 and older read a map with a `lane` key as invalid.

**Breaking:** `relais programme capacity` counts the whole host. `free` (and `--json` `free`) is now the number of ticket sessions that may still start: the slot cap plus a headroom of 2, less the live ticket sessions of every programme, and 0 while load shuts the host slots. Slots held by other sessions are reported and no longer subtracted. `--json` adds `host: {cap, sessions, headroom, free}`, `load_gate` and `load_shut`. Set the headroom with `RELAIS_DRIVE_SESSION_HEADROOM` or `[drive] session_headroom` in machine.toml.

## v0.119.0

relais keeps only the repositories in use on disk. When free space is under the floor, the tick can now also remove the build output of an idle checkout, then the whole checkout, least recently used first, until the target is reached. `relais programme reclaim` does the same by hand, and removes a whole checkout only with `--yes`. A checkout goes only when it has been idle for 24 hours, origin has all its commits, and it holds no uncommitted, unpushed or stashed work, no ignored file that cannot be rebuilt (such as `.env`), no linked worktree, no local config or hook a clone would lack, and no programme with work left; anything that cannot be checked keeps it. `--dry-run` names each one with `would free` or `kept: <reason>`. A removed repository is cloned back before a ticket that needs it starts, when its origin moves, or when one of its tickets comes due; a clone that fails holds only the tickets that need it, and one that fails for an hour pages. `relais programme repos` lists the repositories with their origin and `relais programme repos clone <name>` brings one back by hand. `list` and `next` say on stderr which programmes are in a removed repository.

`relais slots` now says how many slots are running (`1 of 3 running`), why a free slot is shut (load test or ramp), and how many cargo commands run outside the slots. A holder's age counts from its grant, with `waited` for the time queued before it, and the legend reads `[#] busy`.

## v0.118.0

`relais programme rearm <slug> --rerun --ticket <id>` has a held drive event judged again. An event run that ended `HELD person` was final; the command marks the ticket's newest held event in `events.json` under the drive lock, and the next pass with a free run starts one more judgement run, which relaunches, closes or holds the ticket (`rearm --held` starts the ticket with no judgement). It reads the map, found from the current directory or `--dir`, and writes nothing when it refuses: exit 8 on a paused map, 3 when a live session holds the ticket, 2 when the ticket is not open or its newest event is not held. A second call prints `already re-armed`; a mark whose event no pass makes any more is dropped, and the pass says so. When `relais programme relaunch` claims a ticket but cannot launch it, it now gives that claim back and prints `"stopped": "launch_failed"` on stdout, and the event run ends `HELD wait: launch failed`, so the tick tries again instead of paging.

The `programmes` CI job now enforces allocated ticket ids. `scripts/check-programmes.sh` runs `relais programme check --with-ref origin/main` with the `refs/programmes/ids/*` refs fetched, and fails (exit 2) on any ticket added since the merge-base whose id `relais programme new-ticket` did not reserve for that stem, including a numbered ticket (`f224-…`) or a name outside the word lists; it exits 23 when the id refs were not fetched. A duplicate legacy id now exits 2 as well (it was 1); 1 now means relais failed to check a map. The never-allocated message now names `relais programme rename-ticket <slug> <stem>`. A pull request that adds a numbered ticket goes red until the ticket is renamed with `relais programme rename-ticket`. Legacy numbered tickets already on main stay valid.

A tick no longer walks every `subagents` directory under `~/.claude/projects` to find a session's transcript: a lookup reads only `<projects>/<slug>/<id>.jsonl`, following a symlinked slug, so a `.jsonl` deeper than that is no longer found.

## v0.117.1

- Re-release of v0.117.0, whose tag named the release commit instead of main's merge, so its release found no main run and published nothing. Same content.

## v0.117.0

`relais programme check` asks git for the `origin` of a checkout it matches by name, so an `include`, an `insteadOf` rewrite or an uppercase `URL` key no longer hides a renamed checkout, and it names a checkout whose origin it could not read (follow-ups f359).

`relais programme rearm <slug> --held --ticket <id>` releases a ticket whose newest launch ended held or with no report, on a map the tick drives, where `claim`, `launch` and `relaunch` all exit 8, paused or not. The release is recorded in the programme's `events.json` under the drive lock; the launches that ended before it no longer pin the ticket to their events, so the next pass starts it (from the frontier, or on its `prog/` branch when one is parked there) once no judgement run of it is at work, and that launch clears the release. A `DONE` row's fold is never released. Only a ticket a held or ended event names can be released (else exit 2, listing the ones that can); a second release prints `already released`; a busy lock exits 1 with a retry hint that keeps `--held --ticket`. `--json` adds `"released": [{"ticket", "state"}]` (`next_pass`, `after_run`, `already`). `drive --dry-run` says `released <id>: would launch`, `: waits on a judgement run` or `: not startable`. The tick-driven refusal of a hand `claim` or `launch` now names this command when it applies.

New programme tickets get a two-word id that cannot collide. `relais programme new-ticket <slug> --name <name>` reserves a word pair such as `amber-otter` as the forge ref `refs/programmes/ids/<slug>/<pair>` and writes `<pair>-<name-slug>.md`; exit 23 means the forge cannot be reached and nothing was written, so the line goes back to the inbox. `relais programme rename-ticket` gives a ticket a fresh id, `relais programme ids <slug>` lists the reservations, and every ticket verb accepts the bare pair (exit 24 when it names no ticket). `relais programme check` reports ids never allocated, numbered tickets added after the allocator and unfetched refs, as warnings for now. The programme skill and the fold brief tell sessions to file with `new-ticket`.

## v0.116.0

`relais programme holders [--json]` is a read-only view of what is held. It merges the selected shared state's own list (`SharedState::holds`) with this node's programme claim files, one row per (kind, resource): the primary's row wins and the claim file fills only the fields it left empty; a differing holder keeps both rows and warns `conflict` on stderr. Until relais-fabric implements the list the view is this node's claims only and says so: a `relais: warning: local only: …` line and a `next:` line on stderr, exit 0. `--json` prints `{"holds", "complete", "partial", "skipped"}`, `partial` being null or `{"kind", "detail"}`, with unix-second times; a failure exits with the usual table and, under `--json`, prints one `{"error", "exit"}` object.

Internal: the workspace lints clean on the Windows target (`make lint-windows`), and CI's lint job runs it on Linux, so dead code that only a Windows build reports no longer lands.

A host-slot wait that outlives `admission_wait_seconds` while its line still moves no longer uses up the run's `total_seconds`: the time past the admission budget extends the total, so a long queue behind other runs no longer ends a run `budget_exhausted (total)` while its checks are still running. A line that stops moving still ends `blocked (admission_wait_exhausted)`. ADR-0015 is amended.

A rebase that conflicts on a programme `map.md` is now merged entry by entry by a git merge driver, `relais programme merge-map`, instead of stopping. It acts only where git's own text merge would stop and refuses (exit 1, with markers) any shape it cannot decide; a section of more than 2,000 entries is refused. `relais install --git` prints the three `merge.programme-map.*` config commands and the `docs/programmes/*/map.md merge=programme-map` attributes line, and `--write` applies them to the clone's config and the work tree's `.gitattributes`, keeping an explicit `merge=text` opt-out. `relais programme claim` and the drive pass rewrite a missing or stale driver key (config only) when `.gitattributes` selects the driver, `relais doctor` reports the driver as present, stale or missing with its fix command, and `relais programme check` notes on stderr a repository whose maps have no attributes line.

The charting skill and the drive's fold brief now run `relais install --git --write` before committing a map change, so a repository adopts the driver the next time its maps are charted or folded.

The release no longer runs the test suite a second time on the tag: it publishes on the passing, signed run main already made for that commit.

After a checkout rename, `claim`, the main-red guard and a map's `pause` find the repository by its origin name, as `check` does; `frontier` (text and `--json`) prints the checkout's directory name while the ticket files keep the written one.

## v0.115.0

An event run the tick starts for a ticket can now relaunch that ticket: `relais programme claim` and `launch` accept the run's `RELAIS_DRIVE_GRANT=<slug>/<id>` on a map the tick drives, for that one ticket. A ticket session never inherits it, and the pause and live-claim refusals still apply.

The tick's free-space floor now defaults to 15 GiB, down from 20 GiB: on a 466 GB disk the 20 GiB floor kept every programme idle at 19–20 GiB free. `RELAIS_DISK_FLOOR_GIB` still overrides it.

A hand `relais programme claim` or `launch` on an `approved` or `standing` map now exits 8 and starts nothing, because the tick drives those maps (`relais: refused: ... is driven by the tick`). To drive one by hand, run `relais programme drive <slug>`, which takes the same lock as the tick. Setting `pause` in the map's `map.md` stops the tick, but a paused map also refuses a hand `claim` of a new ticket, so `pause` alone does not open a hand claim. A ticket session refreshing its own live claim is not refused.

The programme drive sorts every leftover itself: ticket sessions do the steps their plan names and report the rest under `leftovers:`, folds file, decide or hold it as hitl tickets and end with a `left:` line, and a fold without one is recorded as `left_missing`.

`relais programme relaunch <slug> <id> [--dir <d>] [--session <id>]` claims a held ticket for the calling session and launches it detached, in one command. It never steals: when the ticket is not open, or another live session holds it, nothing starts and the facts print as one JSON line (exit 3). The `HELD` event brief and the programme skill name it instead of the claim-then-launch pair.

Each session state line now carries the session's name, and `relais find-session <name> [--json]` finds a session by it, an ended one included (tab-separated name, session id, state and, for an ended session, its end time; exit 10 on no match). A session that ended before this release carries no name and is not found.

`relais programme graph` names each ticket by its numbered segment, so ids that share a prefix (`an-t71-…`) show as `t71` instead of `an` on every node and every `◂` mark. A node with more than two undrawn blockers names two and counts the rest (`◂t110,t111+4`), which leaves room for its name.

New `relais slots`: a read-only viewer of the host slot holders and the queue behind them, one block per pool (a bar of boxes, a line per holder with its age, the waiting jobs numbered). On a terminal at both ends it runs full-screen and refreshes every second (`?` lists the keys, `q` quits); otherwise, or with `--once`, it prints one plain frame. The terminal shell of `relais programme graph` is now shared (`cli/tui`), and its output is unchanged.

`relais programme graph` draws the live part of a big programme at a glance. In the full-screen viewer, closed tickets two or more hops from any open ticket fold into one row per column (`✓31 t06‥t133`, the first and last id, not a range) and are drawn fainter; `c` unfolds and folds them back. The line under the graph now counts what each side hides by state (`‹ 12 cols ●1 ◆3 ◐2 ✓74`, ASCII `<< >>`), and a minimap row brackets the window among all columns. `--once` still prints every ticket.

The tick now keeps `relais slots` open in herdr's `orchestrator` space, tab `slots`: it makes the space, tab and pane when they are missing and starts the viewer in the pane, never touching a tab or pane of that space it did not make. A closed viewer is made again on the next tick; one that exits before the next tick is made again at most once per 5 ticks. `RELAIS_HERDR=off` turns it off, and the tick's herdr cleanup now leaves the `orchestrator` space alone.

The built-in price list prices `claude-fable-5-2` ($8 input, $40 output, $0.20 cache read, $10 and $16 cache writes per million tokens; fast mode $16 / $80), so `relais report` no longer leaves its spend out of the session-routing and orchestration figures as an unpriced model. The list's version label becomes `relais built-in 2026-12-18`; a `machine.toml` entry for the model still wins.

`relais programme wait` keeps the wait contract (ADR-0114). It gives up after `--wait SECONDS` (default 540, at most 570) instead of 8 hours, and then exits 75 with `rerun: relais programme wait <slug> <id> ...` as the last stderr line; SIGINT and SIGTERM print the same line and exit 130 and 143, and the session keeps running. Exits change: HELD is 10 (was 0), a session that ended with no report is 11 (was 4), no launch record is 3 (was 10). **Breaking for scripts:** `--json` now prints the contract's object (`verb`, `target`, `state`, `exit`, `elapsed_s`, `cap_s`, `polls`, `detail`, `rerun`); `exit` is the verb's exit, and the old keys (`ticket`, `session`, `report`, `result`, and the session's status as `session_exit`) moved under `detail`. It still polls every 200 ms, a stated exception since it reads a local file. The ticket-session brief now says `Bash timeout set to 600000 ms`.

`relais doctor` has a `tick` line: it warns, with the age and the restart command, when no tick has run for 5 minutes while a map is being driven. `relais programme tick` now touches its heartbeat when it starts and when it returns, so a hung or killed tick reads stale.

The typed rollback note now says how many of its counted runs were budget
stops the arm caused, so a recipe that fails its checks reads apart from one
that runs out of budget.

The programme drive no longer launches tickets onto a red main. Before it starts a ticket, a pass reads the last completed CI runs on the default branch of each repository the ticket touches, through `gh`, and judges each job rather than the run's conclusion. A job is red when it failed on two consecutive runs or on a re-run attempt. A cancelled, skipped or never-started job (the macOS runner that is never acquired) does not count. While main is red, the pass starts only tickets marked `repairs_main = true`. It says `main red since <sha9>: <jobs>` once per change, files one repair ticket, reusing an open ticket or PR that already names the job, and lifts by itself on green. Events held with `HELD wait: main red` run again on the first green pass. CI that cannot be read fails open with one warning. `RELAIS_MAIN_RED_GUARD=off`, or `[drive] main_red_guard = false` in `machine.toml`, turns the guard off. An older relais rejects a `machine.toml` that holds `[drive]`, so upgrade before adding it. The new `relais programme next-id --dir <map dir>` prints the next free ticket id, counted over main and the ticket files of open PRs, and `relais programme list` shows main's red state from the cache.

`relais wait run <id> [--wait SECONDS] [--json]` waits for a relais run under the shared wait contract (ADR-0114): it reads the run's state on a 5 s to 30 s jittered schedule and ends by itself at the cap (default 540 s, at most 570). Exits: 0 accepted or accepted_by_person; 10 failed, budget_exhausted or cancelled; 11 needs_review, needs_decision, blocked or interrupted (the state says which; a person or `relais resume` acts), or five failed reads in a row after one worked; 75 still running at the cap, with `rerun: <command>` as the last stderr line; 3 no such run; 1 the ledger was never readable; 2 usage; 130 and 143 on SIGINT and SIGTERM, which stop the waiting and never the run. Replaces `relais status <id>` in a sleep loop. `programme wait` keeps its name: it waits on a launch session, not a run.

## v0.114.0

herdr now shows only live work. When a ticket session ends (DONE or HELD) its follower starts a detached `relais programme close-pane` (hidden) that closes the pane, then its tab and space when each empties; the end line and the `cd ... && claude --resume` command move to a file beside the launch record, and `relais programme launches` prints them (`--json` gains `end` and `resume`). Each tick sweeps at most 8 panes: `[ended]` ones, ones whose launch record says the session is dead, and the tabs and spaces they leave. The per-tab cap of 6 ended panes is gone.

New `relais programme graph <dir>`: a programme's tickets drawn left to right by dependency depth, full-screen in a terminal (arrow keys scroll, `f` follows the worked tickets, `q` quits) or as one plain frame with `--once`. Each herdr programme tab the tick opens now carries it in a `map` pane above the ticket panes; the map closes with its tab, or by itself after 2 minutes with no live session. Programme loads (`frontier`, `show`, the graph) judge only the branches of open tickets, so `follow-ups` loads in about 5 s instead of 45 s.

The tick's wait run now answers an offer to file tickets or follow-ups with yes (flaky tests above all) instead of holding the session for the person: it resumes the session with `file them now, without asking`.

## v0.113.0

The `work` budget and both wait budgets (`admission_wait_seconds`, `disk_wait_seconds`) are now charged on the awake clock: a host sleep consumes `total` only, and `total` stays on wall time as the end-to-end cap. A run whose laptop slept in the middle of verification no longer ends `budget_exhausted (wall_clock)` or `blocked (admission_wait_exhausted)` / `blocked (disk_low)` because of the sleep; one that sleeps past `total`'s headroom ends `budget_exhausted (total)`, exit 5 as every budget stop, and the remedy is a larger `limits.total_seconds`. `wall_clock` keeps its name and now counts awake work seconds. A `work` stop that still carries a minute or more of `suspended_ms` is a genuine exhaustion with a sleep beside it, and keeps the v0.76.0 reading (errored, "host suspended N min"). The `waiting_for_slot` event's `waited_s` stays wall time. ADR-0015 (carrying `execution.resource-budgets`) and ADR-0010 are amended.

The typed rollback now counts a promoted research recipe's own budget stops
as not accepted, and their spend counts. Two causes are counted: the attempt
ceiling, and the work budget with a host suspend under a minute. Every other
budget stop (spend, admission, total, repair floor, work lost to a host
suspend of a minute or more) stays unknown, as does a stop with no stored
cause and every stop of a revision first trialled before the cause rule.
ADR-0006 section 3 is amended.

The `programme` skill asks a grilling ticket's frontier as one proposal round in text instead of AskUserQuestion dialogs (decisions ADR-0112, `work.person-decisions`): reversible, taste-free questions are decided and listed under Decided; the rest are numbered by impact with a `Why not` line; replies are `ok`, `3b`, `ok up to 3` or free text, read back in one line; answers are tagged `accepted`/`chosen`, and Decided items keep `decided-by: agent`. Charting drafts the Destination for the person to edit.

## v0.112.0

A `prog/<slug>/<id>` branch merged into the default branch by a merge commit no longer holds its open ticket: `relais programme frontier` lists the ticket as ready again once the branch has no claim. relais tells it from a fresh claim by where its tip sits: a merged branch's tip is on the default branch but off its first-parent history, a fresh claim's tip is on it. A branch merged by fast-forward still reads as a fresh claim, since git alone cannot tell the two apart; once its work has landed, release it with `git push origin --delete prog/<slug>/<id>` and `git branch -d prog/<slug>/<id>`.

relais no longer has the `handoff` programme claim kind: `claim::Kind` keeps `work` alone, and nothing reads or writes a handoff. Breaking: `relais programme next --claim`, a hidden no-op since drive-only t14, is removed, so an old caller that still passes it now gets clap's exit 2; claim each ticket with `relais programme claim <slug> <id>` instead. A `kind = "handoff"` claim file still on disk reads as expired: it is never held, not counted in flight, and swept. Work claims are unchanged on disk. The hidden `relais programme session --previous` is still accepted and ignored, with no output, for plugins older than this release; the plugin no longer passes it, and its pane drops the `holder: "previous"` view and the `◀ next` marker.

A command that would exit 0 now exits 1 when its stdout write failed for a reason other than a closed pipe (a full disk, an I/O error), after one `relais: writing stdout failed` line on stderr: the reader received truncated output. This covers `relais status` and the `native` plugin commands, among them `native decide-nonce`, whose nonce was minted but never delivered. A closed pipe still ends quietly with the exit the command decided, and any outcome other than success keeps its code. `relais resume` writes through the same quiet writer, so it no longer panics on a closed pipe.

A stamp check's exit 4 is counted a warn pass from greengate's `greengate-states` line (a gate's state `passed-under-warn`) when the log has one; the prose `not stamped: passed under warn` is read only from a greengate that predates it (f185).

On a programme map with a `## Goal anchor`, the drive's fold now judges each closed ticket against the anchor and ends its answer with `drift: serves|widens|contradicts — <line>`. A `contradicts` files a decision ticket and pauses the map in the fold's PR; the next pass appends `drift_contradicts` to `orchestrator/events.jsonl`, the notifier pages `PAUSED` (or `HELD` when no pause is seen), and the digest lists it under `drift`. A held pass is a successful pass that launches nothing. When no pause landed, the drive starts nothing until a `pause` appears on the map, which releases the hold. A fold that writes no drift line on an anchored map is recorded as `drift_missing`.

A map's front matter takes `charter_tickets = <n>`, the number of ticket files when the person approved it. A drive pass on a map holding more than twice that many ticket files starts nothing, reads `idle: scope tripwire: ...`, and appends a `scope_tripwire` line to `orchestrator/events.jsonl` (once per distinct ticket count) until the person raises `charter_tickets` or pauses the map. A map without the key is unchanged. A relais older than this reads a map carrying the key as invalid, so install this one before writing the key.

`relais native router-state` now serves a learned adjustment (ADR-0018): one `adjustments` entry, `{relation, kind, band, scope, step: -1, activation_id}`, for each active row of the new `router_activations` table, and only to a plugin that sets `RELAIS_ROUTER_ECHOES=activation_id` on the call. The plugin lowers the table's tier one step in an activated stratum, explores up with probability ε, yields to the person's pins, named or excluded model, mode and hold-out, and writes `activation_id` on its decisions (`router-observe` accepts it, listed in `accepts`). Nothing writes an activation yet, so `adjustments` stays empty until the learner ships. The ledger moves to v53 (`router_activations`, `router_decisions.activation_id`, and the label policy on each exploration stop row): an older relais refuses a v53 ledger, so a downgrade needs the ledger restored.

A run that stops on `scope_exceeded` now asks the orchestrating session to judge it. The outcome message and the relais skill both say to read the out-of-scope paths and their diff against the objective. Then `revise` with `widen_scope` when the objective needs those edits, `revise` with a rewritten `successor_contract` when the worker strayed, and `reject` or `abandon` when the direction is wrong. Until now the skill told the session to answer every such stop with `widen_scope`. The overflows relais settles itself (test-only, one small file) are unchanged.

`relais recipe`, `install`, `plan`, `replay`, `orchestrator`, `coordinator`, `learn`, `run` and `doctor` no longer panic (exit 101) when their stdout pipe closes: the remaining lines are skipped and the exit code is the command's own. A stdout write that fails for another reason (a full disk) is said once on stderr and turns exit 0 into 1, as `status` and `resume` already did.

`relais decide --answer approve` on a run stopped on `scope_exceeded` is now refused (exit 2), naming `revise`, `reject` and `abandon`. SPEC §8 already said a scope violation is never accepted; until now the CLI recorded the approval.

## v0.111.0

relais reads greentopo's `--json` error message where greentopo 4.0.0 writes it. When `greentopo resolve --json` fails (exit 1, 2 or 3), greentopo 4.x puts its one-line error document on stderr and leaves stdout empty. relais used to read only stdout, so it reported `unparseable output: ""`. It now reads the document from stderr first, then from stdout (greentopo 3.x), then takes the first stderr line (a usage error is plain text there). Any exit other than 0 and 4–7 is reported as a failure, never as a verdict. Its exit code is the process's own, and greentopo's text in the message is cut to 200 characters with control characters escaped.

## v0.110.0

`relais programme drive` now finishes half-done tickets before it starts new ones, and gives event runs a fairer cap. A pass with an `ended` or `held` event left without a model run (over the cap, or in network or disk backoff) launches no ready ticket for that programme and says why: `held back launches: N ended/held ticket(s) wait for their event run`. Pending events run in the order ended, held, drained, relay and waiting, then done, so a judgement is never stuck behind closure folds. The cap is split by kind: `done` runs (the small model) get their own 6 a pass and 200 a day, counted over `done` entries only, while judgement runs (every other kind, the root relay and wait runs included) keep 3 a pass but now get 60 a day instead of 20, counted over the other entries. The `over the run cap` line is said once per event per day for a programme (kept in `capped.txt` under its drive state directory), not on every pass.

## v0.109.0

The brief `relais programme launch` gives a ticket session now says that, when the ticket changes code or config, the first commit is the plan `docs/plans/<date>-<slug>.md` with the ticket's own `ticket: <repo>:<slug>/<id>` key filled in, and that the push guards recognise the ticket only by it (follow-ups f79). A session that skipped that file had its push refused and reported `HELD`.

A `HELD` report whose reason names a preview, on a ticket branch that carries no plan naming the ticket, is now relaunched by the drive instead of recorded as a hold, once per ticket, and `relais programme launch` tells a session started on such a branch to add the plan and land (follow-ups f80). A preview refusal there came from the missing plan, not from a need for a person (ADR-0098).

The `conformance` feature of the `relais` crate now builds on its own: it enables greenlift-core's `testing` feature, which its suite needs, so a client such as `relais-primary` no longer needs its own dev-dependency on greenlift-core (follow-ups f78). The contract changes from "`conformance` plus the client's own dev-dependency on greenlift-core" to "`conformance` implies `testing`": enable `conformance` from `[dev-dependencies]` only, never `[dependencies]`, since it also builds greenlift-core's failpoints and PTY helpers. `make lint` and CI now check the crate with that feature alone.

The brief of `relais programme launch` now tells a ticket session that its turn ending takes its relais runs down (`driver_gone`), so it waits for an open run in foreground `sleep 60; relais status <run>` calls and reports `HELD` on a run that does not succeed (follow-ups f83).

`relais programme follow` now exits 0 quietly when its stdout write fails with `EIO` and stdout is not a regular file, which is what a closed herdr pane gives a follower that ignores SIGHUP; before, it printed `relais: follow stopped: Input/output error` and failed. An `EIO` on stdout redirected to a file still fails and says so (t41).

A successor intent run that exits without a `done` line (for example `needs_review`, exit 9) now tells the model which outcome the exit code names and where to read its reason, and its pipe is read even when the spawn hook does not claim it (follow-ups f74).

`relais programme check` accepts a ticket's `repos` name when exactly one checkout under the root has an `origin` of that name, so a renamed checkout directory no longer breaks it; an unmatched name now says to run a repos-only sweep (follow-ups f59).

`relais programme tick` removes a closed ticket's worktree once its work is on origin (`relais programme reap` runs that step alone), starts the worktree sweep about hourly, and under a free-space floor (`RELAIS_DISK_FLOOR_GIB`, default 20 GiB) starts and resumes nothing, runs no event model run, and pages once (fleet-orchestrator t42).

`relais programme launch` now opens a viewer pane in herdr for each ticket session it starts (workspace `relais`, one tab per programme, the pane named after the ticket), running `relais programme follow <session>` so the person can watch the session live; the follower marks its pane `[ended]` when the session ends, and a launch closes a tab's ended panes beyond the last 6. The sessions the watcher resumes get a pane in the `sessions` tab, named `driver <id>` or `root <id>`. herdr is never on a launch's path: a failure writes one watch-log line per cause; the launches that follow within about a minute skip herdr, each say so in the log, and get their pane when herdr answers again (`RELAIS_HERDR=off` turns the panes off; `RELAIS_HERDR=<path>` names the program) (fleet-orchestrator t35, t38, t40; follow-ups f89).

## v0.108.0

The tick's daily spend now counts the sessions it resumed (fleet-orchestrator t33). A dead driver or a dead detached root session that `relais programme watch --all --resume` resumes spent outside the budget; the measure behind `orchestrator/spend.json`, the budget steps and the real-spend stop now reads their resume stamps (`watch/resumed/`, `watch/roots/resumed/`) and counts each from its first resume today. A resumed session is never estimated: an unreadable one keeps its recorded rows and leaves the spend a lower bound, with one stderr line, as does an unreadable stamp. A session counted twice (a launch record written twice) now counts once.

A wait run that ends `HELD` now reaches the phone (fleet-orchestrator t32). When the tick hands a waiting headless session to a model run and that run ends `HELD <reason>`, the next `relais programme watch --all --resume` appends one `wait_held` line to `orchestrator/events.jsonl` (with `session`, `run`, `event`, `wait_at`, `cwd` and `reason`), says `held wait <session>: …` with the command to resume it, and `relais programme notify` pages `HELD WAIT <session> - <reason>` once per wait. The daily digest lists it under held as `wait <session>`. A run that ends `DONE` is judged once, with no line; a run with no report still pages nothing.

On a subscription host (`notional` spend) the brownout now follows the subscription's own limits instead of a UTC day (fleet-orchestrator t34). A rolling 5-hour window (`RELAIS_ORCHESTRATOR_WINDOW_BUDGET_MICROS`, default USD 102) raises the warn and downshift steps and lets them fall as the window rolls past the spend, with one `budget_lift` line; a week from Monday 00:00 UTC (`RELAIS_ORCHESTRATOR_WEEKLY_BUDGET_MICROS`, default USD 5026) is paced across its days, today's share being what is left of it divided by the days left. The larger step applies. On notional spend `RELAIS_ORCHESTRATOR_DAILY_BUDGET_MICROS` is no longer read (a warning says so). `relais orchestrator start` prints both windows, today's share and what set the step, and re-measures when the tick's `spend.json` is over 10 minutes old. Real spend keeps t28's daily budget and stop.

`relais programme claim` now records the ticket in greenbelay's owner store itself, by running `greenbelay owner claim --ticket <repo>/<slug>/<id>` once the claim is written (follow-ups f41), so greenbelay can drop its hook that watched for the command. It runs only when the claim is the calling Claude Code session's own (`CLAUDE_CODE_SESSION_ID`), in the caller's directory, bounded at 5 s. Without greenbelay nothing changes; a refusal or failure prints one `relais: warning:` line ending `the relais claim stands`, and the exit status is unchanged. greenbelay also takes the caller's worktree: a driver claiming from the main checkout takes that checkout in greenbelay's store.

`relais programme next`, `list` and the session-start survey no longer drop repositories with `os error 24` in a shell whose open-file limit is low, such as a macOS Terminal at launchd's 256 (follow-ups f74). Every git process the programme scan starts now takes a permit from one gate sized from the soft `RLIMIT_NOFILE`. A git that cannot start for lack of descriptors is tried once more alone after the gate drains. A repository that still fails is named in one summary on stderr, `relais: N repositories skipped: too many open files (ulimit -n is <n>)`, with at most three paths and the remedy, instead of one line each, and the command exits as for an unreadable programme.

A verification queued for a host slot now says when its lease heartbeat fails, once per wait, as a `host_slot_wait_heartbeat_failed` warning on stderr and in the run's events: `lease <id> heartbeat failed: <error>`, or `lease <id> unknown to the coordinator (revoked or restarted)`, each ending `still queued; run relais doctor` (follow-ups f45). The wait goes on as before. A lock that fails before the command joins the host-slot line now writes a `deferred` row ending `io_error` to the wait journal, so the wait percentiles count it; the command still runs unqueued. The stderr lines written during a host-slot wait no longer panic on a closed stderr.

`relais doctor` names an integration binary that is a dangling link (or a directory) as found, with the run's own blocker sentence: ``required integration `greentopo` is found at `<path>` but it is not a runnable file; reinstall `greentopo`, or set [integrations] greentopo = "optional" in relais.toml`` (follow-ups f55). It used to say the binary was not on PATH. An optional one is a `!` warning that names the path and says to reinstall. The run probe now applies the same check to a declared `bin`, bare or with a path, and the sentence puts the path and binary in backticks.

A `--json` command whose reader closes stdout early (`relais trust show --json | head -0`) now exits as it would have, with nothing on stderr; it used to panic with exit 101 (follow-ups f58). Every JSON document and error object goes through one writer that treats a closed pipe as success. `relais report runs --json` joins the `{"error","exit"}` contract: a failure prints that object on stdout instead of nothing, and a failed write's stderr line reads `relais: writing stdout: …`.

`relais programme launches` now says what each running ticket session last did: its text detail ends `· last <tool>, <m> min ago` and `--json` gains `heartbeat` (`{"tool","at"}` or null), the session's last tool call read from its transcript (the tool's name, and a `Bash`, `Agent` or `Task` call's own description, never its command). A `launch` that waits prints the same on its five-minute `still running` line and keeps it in the launch record; `wait` prints it too. The plugin pane draws one row per launched ticket under the programme window, or alone when the session holds no ticket, read on the events it already reads on and after a `relais programme launch`, `launches`, `wait` or `drive` command, never on a timer (follow-ups f69).

`relais programme watch --all --resume` now logs a resume that exited non-zero, once, on stderr and in `<state>/watch/actions.log`: `failed <session>: its resume exited <code> (see <stem>.err); resume it with: claude --resume <session>` (`failed root …` for a root session, `(likely signal <n>)` above 128, `cd <cwd> &&` when its transcript names one) (follow-ups f68). It used to log only `resumed`. The tick prunes `<state>/watch/roots/resumes` after 7 days too. The line reports another process's failure: it does not change the tick's exit status.

`relais report` gains an outcome section by worker model (`model_outcomes` in `--json`, report schema 21; follow-ups f62): one row per model of the worker that wrote a run's candidate, a `kind: verify` run credited to its candidate's source and the source counted `superseded`. Each run lands in one bucket — accepted (relais's own or an approval), salvage contained / uncontained / unknown by the actor who answered, or a stop by reason classed work, infrastructure or other — and the rate counts a contained salvage as a success and keeps infrastructure stops out.

A programme map may carry an optional `## Goal anchor` after `## Destination`: items `- G1: <goal>`, `- N1: <non-goal>`, `- S1: <stop condition>`. A ticket may name the goals it serves (`serves = ["G1"]`) and an `invariant` its plan and reviews hold it to. On a map with the anchor, `relais programme check` refuses an open ticket with no `serves`, a `serves` id the anchor lacks and one naming a non-goal or stop condition; a map without it checks as before (follow-ups f73).

`relais programme wait` now waits for a session's exit status before it reports (follow-ups f71). A session writes its result before it exits, and the detaching shell writes the status a moment later, so `wait` could print `"exit": null` for a session that had exited 0, and could pass the `DONE` of a session that then exited non-zero. It now polls the status for up to 30 s while the session runs, and for 2 s once the session is gone. When the session keeps its status back past 1 s, stderr says `waiting up to 30 s for its exit status`. A report left with no status gets a `relais: warning:` line saying it went unchecked.

`relais programme check` warns about an open dated ticket whose `## Look at` names a path under `/tmp`, `/private/tmp` or `$TMPDIR`, which a reboot can empty before the measure is taken (follow-ups f75): ``dated ticket (due <due>) reads `<path>`, which a reboot empties; record `Before-count: <n> (<date>)` under `## Look at` ``. A filled `Before-count:` line in that section silences it; the exit code is unchanged. The programme skill now says a before/after measure records its before-count when it is charted.

`relais programme launch` now frees greenbelay's owner record of the driver's ticket once the relais claim is handed to the ticket session (follow-ups f76), by running `greenbelay owner release --ticket <repo>/<slug>/<id>`, so the session's first claim takes the record instead of warning exit 3. It runs only when the driver is the calling Claude Code session (`CLAUDE_CODE_SESSION_ID`), in the caller's directory, bounded at 5 s. Without greenbelay nothing changes; a refusal or failure prints one `relais: warning:` line and the launch goes on.

relais's `cargo test` is declared as the pre-push gate `cargo-test-linux` for `x86_64-linux` and runs on the homelab cluster through greengate's detached lane (4 CPU, 8Gi); CI's Linux test leg skips when `cluster-signer@x86_64-linux` signed that pass for the tree (homelab-offload t34).

A run whose host-slot line kept moving no longer ends `admission_wait_exhausted` on a worker launch that the coordinator granted at once. The launch's wait for model-work admission started timing before the ask and charged on drop, so after host-slot overruns had left `admission_wait_seconds` one millisecond short, even an immediate grant spent it and the next host-slot wait ended the run (t40, run-661e815b8df8c-1329d). The wait now starts at the first `Queued`.

## v0.107.0

The tick now drives every approved or standing, unpaused programme: `relais programme drive <slug>|--all` runs one pass under a per-programme drive lock (claims and starts the ready tickets with the new `relais programme launch --detach`, releases the claims of ended sessions) and starts one fresh `claude -p` per event, a small model (`haiku`) for a clean `DONE <PR>`, a larger one (`opus`) for a `HELD`, a session that ended with no report, or a drained map (`RELAIS_DRIVE_SMALL_MODEL` and `RELAIS_DRIVE_LARGE_MODEL` override them; at most 3 runs a pass and 20 a day per programme). `relais programme tick` runs `watch --all --end-dead --resume` and then `drive --all`; the launchd job runs `tick` now, so re-run `relais install --watcher --write` to rewrite an installed plist (set `RELAIS_PROGRAMME_ROOT` to the directory whose repositories hold the maps). `--dry-run` prints what a pass would do. Nothing starts while the stop file is present, the map is paused or not approved or standing. The programme skill's drive loop shrinks to "run `relais programme drive`". A pass stopped by SIGINT or SIGTERM finishes its step, releases the claims it took with no session and exits 130 or 143; the tick's model runs count toward the daily spend ceiling, and the ceiling no longer reads a session's result file as a launch record.

The orchestrator's daily spend ceiling is now a graded budget (fleet-orchestrator t28). The tick warns at 70% of the day's budget, launches new ticket sessions on `sonnet` with their `relais run`s capped at the implementation tier at 85% (one escalation above the cap stays; a second failure holds the ticket as `HELD budget` until the next UTC day), moves the driver resume and the large event model to `sonnet` at 95%, and stops at 100% only where the spend is billed: `RELAIS_ORCHESTRATOR_SPEND=real|notional`, inferred `real` when `ANTHROPIC_API_KEY` is set. A subscription host (`notional`, USD 370 of priced tokens a day by default) never writes a spend stop; a billed one keeps t23's USD 25 stop. The budget is `RELAIS_ORCHESTRATOR_DAILY_BUDGET_MICROS` (t23's `RELAIS_ORCHESTRATOR_DAILY_CEILING_MICROS` still read). Each step writes one `budget_warn` or `budget_downshift` line to `orchestrator/events.jsonl`. A ticket or a map can hold the downshift back with `model_floor = "opus"` or `budget_downshift = "never"` in its front matter (logged as `budget_downshift_skipped`). A session whose cost is unknown now adds an estimate instead of zero, named in `spend.json`. New: `relais programme launch --budget-cap implementation`; `relais orchestrator start` prints the day's step and which spend it counts.

The tick now pages and posts a daily digest (fleet-orchestrator t19). `relais programme notify` posts to one Discord webhook, the `sessions` channel's, whose URL is read from `~/.config/relais/discord-sessions-webhook` (owner-only; never a flag, an argv entry or a log line: curl takes it on stdin). It pages at once, once per kind, subject and UTC day, what nothing else can settle: a ticket still held after its model run (`ticket_held`, now with the ticket's title), a session given up after its retries (`session_given_up`, newly written by the watcher and the drive), the kill switch tripped. Once a day, after 08:00 local time, it posts the last UTC day's digest written by code: started, closed, held, given up, kill switch, resumed, relayed, attached sessions waiting or idle, and the day's spend. `relais programme tick` runs it after the drive (`--quiet` keeps only errors); `--dry-run` prints the bodies, `--digest <day>` posts a past day's digest now. With no webhook file it does nothing. To turn it on: create the channel's webhook and write its URL to that file with mode 600.

A pause no longer cuts off a session already on its ticket (fleet-orchestrator t29). On a paused map, `relais programme claim` on a ticket the session holds as a live work claim refreshes it and exits 0, as it did before the pause. Every other claim on a paused map still exits 8 with the `is paused:` line, `--steal` included. A session whose end was recorded gets no refresh. A map's pause stops new work; it no longer stops the session already doing it.

The tick now watches root sessions, the Claude sessions no programme claim names, from their own hook lines (`<state>/sessions/*.state`, last 24 h). `relais programme watch --all --resume` (which `relais programme tick` runs) resumes a dead detached session that died mid-turn with `claude --resume <id> -p`, at once, 1 min and 5 min after, then gives up with one `session_given_up` line in `orchestrator/events.jsonl`; starts one fresh `claude -p` on a clear-relay `next:` line whose relay failed (under 1 h old) for a dead or detached session, skipping drive lines the tick already drives; and hands a headless session found waiting on the person to one model run. A session with a terminal attached is never acted on and is listed with every other root session in `<state>/watch/roots.json`. Each action is one `actions.log` line with `-` for the programme; nothing starts under `relais orchestrator stop`, which prints `would …` lines once. The relay starts and wait runs count toward the spend ceiling (3 a pass, 20 a day).

A dead terminal session is no longer resumed by the tick as if it were headless (fleet-orchestrator t31). A `claude` started in a terminal from a shell that inherited `CLAUDE_CODE_ENTRYPOINT=sdk-cli` registers as `sdk-cli`; once it died, `relais programme watch --all --resume` read only that entrypoint and could resume the person's session headless. `relais native session-state` now records `"tty": true|false` in each hook line of a session whose entrypoint is not `cli` (a `true` stays for the life of the process), and the tick reads it for a dead process: a recorded terminal leaves the session to the person. `watch/roots.json` rows show the terminal evidence as `tty`. Lines written before carry no `tty` and are judged as before.

`relais programme launch` now reads the map's `pause` key (fleet-orchestrator t30). On a paused map it starts nothing and exits 8, as `claim` does, with the same `<slug> is paused: …` line on stderr, then `relais: <repo> <slug> <id>: nothing started; do not retry until the pause lifts`. The driver's own claim on the ticket is released (the line then names it), so no claim is left to a session that never ran; a claim a running ticket session holds is left alone. The pause is read before the kill switch: a paused map with the orchestrator stopped exits 8, not 3.

## v0.106.0

A programme ticket's size handoff is now pushed with its `prog/` branch, so a session that moves to another node finds it. The programme skill's ticket protocol says so; `frontier` and `launch` needed no change.

A launch run by a `RELAIS_LAUNCHER` program, or with `relais programme launch --actor`, is recorded as a cluster actor (programme agents-many-nodes an-t49), and `relais programme watch` never judges such a session `dead`: with no process found on this host it reads `unknown`, so `--end-dead` frees nothing and a driver never relaunches it. Its JSON row carries `actor: true` and, when the launcher set `RELAIS_LAUNCHER_RESUME` (`{session}` replaced) at launch, a `resume` command; a stderr line `unknown <session>: runs in a cluster actor ...` names it. An unreadable launch record stops `watch` with an error rather than reading a session as no actor. A dead Mac-side waiter can no longer cause a second launch of a ticket an actor still works on. The launch record gains `actor` and `resume` (absent reads `false` and none).

`relais orchestrator stop` and `start` are the kill switch for every programme session the tick starts. `stop` writes a stop file under the state directory: `programme watch` then resumes no dead driver, and `programme launch` refuses before it moves a claim (exit 3, stderr naming the reason). Running sessions and their claims are left alone, and `watch --end-dead` still frees dead claims. `start` lifts the switch. A daily spend ceiling trips the same switch when the day's cost of the sessions the programme launched passes USD 25 (UTC day; `RELAIS_ORCHESTRATOR_DAILY_CEILING_MICROS` sets it). The ceiling is a lower bound: a session with an unknown cost adds nothing. Every stop and trip appends one `kill_switch_tripped` line to `orchestrator/events.jsonl`.

The `programme` skill's Drive no longer holds a UI ticket for a missing `evidence:` preview (ADR-0098): the person's approval of the programme covers its tickets' previews, and the ticket ships with its guide and screenshots in the pull request. A ticket is still held for a secret, `sudo`, a physical step, or a rework that survives its delta.

## v0.105.0

Tickets now come before follow-ups (ADR-0017). `relais programme capacity --ready <n>` records a ticket map's unclaimed ready tickets as demand. A standing map such as follow-ups then leaves those slots free, and keeps 1 slot free while a ticket driver is live (at a cap of 2 or more). It uses the whole host when no ticket driver is live. The record ages out 5 minutes after its last refresh, and `--ready 0` clears it. `--json` gains `priority`, `demand`, `cushion` and `yielded_to`. With `--ready`, the command writes a file for the first time; a write that fails only warns. The programme skill's drive passes the flag, refreshes it every 2 minutes, and clears it when the drive stops. Running sessions are never stopped.

## v0.104.0

The relais worker prompt carries every active code rule, judged and tool-checked alike, as one `` `id`: statement `` index line in a single "code rules in force" block (ADR-0096), under the existing 64 KiB budget, instead of the judged rules in full; the worker fetches a rule's body with `greentopo_rule` before relying on its detail. A rule with no statement still records the text-unavailable gap, no rule id appears twice in the worker prompt, and the `guidance_index` event now lists every indexed id. The reviewer's rule rendering is unchanged.

## v0.103.0

A launchd job notices a dead programme driver and resumes it (programme drive-only t22). `relais install --watcher --write` (macOS) installs `~/Library/LaunchAgents/relais.programme-watch.plist`, which runs `relais programme watch --all --end-dead --resume` every 60 s; `relais uninstall --watcher --write` removes it. `watch --all` reads every programme in the claim store, each row led by its slug (`programme` in JSON). `--resume` resumes a `dead` driver with `claude -p <prompt> --resume <session> --permission-mode bypassPermissions` in the directory it ran in, detached, at most once per 10 min and 3 times in 24 h; a driver with no transcript, or nowhere to run, is not resumed and its claims are freed under `--end-dead`. A resumed driver runs headless with permission prompts off. Every free and resume is a line of `<state>/watch/actions.log`; `touch <state>/watch/no-resume/<session>` opts a driver out. A driver ended by SIGTERM runs SessionEnd and is not resumed.

The single-ticket reservation path is removed (programme drive-only t14): claims now have one writer, `relais programme claim`. `relais programme adopt` is gone and exits 2, and the plugin no longer runs it after `/clear`, so the `ticket not adopted` note is gone too; the successor's read still passes `--previous`. `relais programme next --claim` is hidden and still accepted for one release: it reserves nothing and says so on stderr. Library breaks (0.x): `claim::Intent`, the `claim::Reservations` trait, `shared_state::node::NodeReservations`, `node::reserve_handoff`, `node::reserve_in_empty_programme`, `SlugLock::reserve_in_empty_programme` and the `SharedState::reserve_handoff` method are removed. Existing `handoff` claim files are still read until they expire.

In a `--dangerously-skip-permissions` session (permission mode `bypassPermissions`), relais opens no setup dialog and writes no grant (ADR-0016).
- **Admission:** the plugin starts `relais run` with `RELAIS_PERMISSION_MODE=bypassPermissions`. A repository with no grant is admitted for that run only, recorded as `trust_status = bypass_session`, and nothing is written to `machine.toml`.
- **`mcp__relais__onboard`:** takes "Use these checks" and commits `relais.toml`, but asks no trust question.
- **`mcp__relais__trust`:** asks nothing and grants nothing.
- **`mcp__relais__trust_holdouts`:** confirms nothing. Attached holdouts are skipped, and named ones block.

A later normal session in the same repository is asked as before. A repository with no detected check still asks for a command.

The host-slot wait line names a held slot with no live record `N unrecorded`, the word `greengate slots` uses, instead of `N unknown (old client)`.

A host-slot refusal on stderr no longer ends with `see: relais slots`, a command relais does not have (follow-ups f46). The line now comes from greenharness-slots 6.13's `refused_line_with("relais", None, …)`, so the dead-pid and bare-`held` hints state the reason alone.

## v0.102.0

The `programme` skill's driver reads `relais programme watch` at every refill
(drive-only t21). It runs `watch --json --end-dead`, relaunches a ticket
whose session was `dead` and freed, even on its `prog/` branch, prints
`<ticket>: held: silent <n> min` or `held: watch unknown` with the
`claude --resume` command, and waits out a claim's 8 hours only for a session
`watch` reports `alive`. A relaunched ticket session continues in its
branch's existing worktree.

A programme map may open with a TOML front matter block (`+++`, `status`,
`approved`) whose `status` is `proposed`, `approved`, `standing`, `abandoned`
or `done`, and only an approved, standing or legacy (no front matter) map is
selected and claimed (ADR-0095). `relais programme next` and the session-start
listing skip any other map, and the listing names the proposed ones as
awaiting approval; `next --from <repo>:<slug>` on one exits 22 with
`<slug> is <status>: <next step>` on stderr, and `--from` naming a map with invalid front
matter exits 2 (any other invalid map is reported on stderr, marks the
ready-elsewhere list partial and leaves the exit at 22) with a line naming `relais programme check <map dir>`. `relais programme claim` and `adopt` check the
map first: `claim` on a proposed or abandoned map, or one with invalid
metadata, exits 8 with an empty stdout and the reason on stderr, and `adopt`
skips such tickets with the same line, which ends with a hint to
`git fetch origin` when the map was read from a ref; a done map is a record and still
claims. `relais programme list` ends each row with the status (`legacy` when
there is no block, `invalid` when it is unreadable) and adds `status` to its
JSON. `relais programme check` exits 2 with `path:line` for invalid front
matter and warns about a map with no status and a done map with open tickets.
No caller in `crates/relais/src` reads `programme claim` exit 8 as anything
else. The `programme` skill charts a map as `proposed` and asks the person to approve it in a new Approve step before the drive starts.

## v0.101.0

`relais programme next` now names a drive instead of reserving one ticket (programme drive-only t07, ADR-0092). It prints `<repo> <slug> drive`, a tab and the ids of the programme's ready, unheld `afk` tickets due today or earlier (`--json`: `{repo, slug, drive, ready: [{id, name}], claimed}`), writes no claim and takes no lock, so a busy programme lock no longer exits 1 there. Exit 22 and `parked:` output are unchanged. `--claim` is still accepted, reserves nothing and prints a deprecation line on stderr. The session-start banner's `read a ticket from:` lines become `drive:` lines with the ready count and the `resume <repo> <slug> drive: <ids>` handoff.

A programme driver clears with ticket sessions still running, and the next
driver adopts them (programme drive-only t11). `relais programme launch` now
records each launch in `<state dir>/launches/<session>.launch.json` (0600,
written atomically before the claim moves and again with the session's pid
after the spawn). On Unix the session is now detached from the launcher's
process tree (a short-lived `sh` starts it and exits): Claude Code's
`TaskStop` kills a background call's whole tree, own process group or not,
so a stopped launch call used to take its session with it. The session's
stderr goes to `launches/<session>.err` and its exit status to
`launches/<session>.exit`. `relais programme launches <slug>` lists a programme's
launches, newest per ticket, as `running`, `done`, `held`, `ended` (no
report, with why: the result's problem, a `SessionEnd` tombstone, or `gone
with no result`) or `unrecorded` (a live work claim no record explains; the
calling driver's own claims are left out); `--json` gives one array, and
`--prune` deletes, after listing, the launches of closed tickets and the
`ended` ones older than 7 days, never an open ticket's report. `relais
programme wait <slug> <id>` waits on a session another driver launched and
prints its end as `launch` does (exit 0 report, 4 none, 1 unreadable, 10 no
launch record), releasing a claim the session left. The programme skill's
driver clears when its context passes 200k tokens, at any moment: it stops
its own launch and wait calls (the sessions run on), writes no Handoff pull
request, and ends with the drive line; the next driver starts with
`launches --json --prune` and waits on what runs. The wave boundary and the
"start no agent past 200k" rule are gone.

`relais programme watch <slug> [--json] [--end-dead]` says which sessions of a programme are alive (programme drive-only t20). It lists every session holding a `work` claim (`ticket` when the claim came from another session, else `driver`) and the newest driver that handed one, each `alive`, `silent` (transcript over 30 min old), `dead`, `ended` or `unknown`, from Claude Code's session registry (`$CLAUDE_CONFIG_DIR/sessions`, read-only, `peerProtocol` 1, never a `*.key` file), `pgrep -f <uuid>` and the transcript's age. `--json` rows are `{session, role, state, silent_min, tickets, pid}`. `--end-dead` reads each `dead` row again and frees its claims as SessionEnd would, instead of after the claim's 8 h hold; `unknown`, `silent` and `alive` are never freed.

`relais programme capacity [--dir <dir>] [--json]` says how many ready tickets a driver may start now (programme drive-only t24, specified by t12): the host's slot cap, as greengate sizes it and read from the slot directory relais's heavy commands queue on, less the programme's tickets in flight (its live `work` claims on open tickets) and the slots other sessions hold; a slot held by a claim's session counts only beyond that session's claims. stdout is the number; `--json` prints `{free, held_by_driver, fallback, pools: [{kind, cap, held_by_driver, held_by_others, waiting, free, source}]}` with every key present (`fallback` is `null`, or free text saying why no pool was read: do not parse it), and stderr is empty with `--json` unless the pool is absent or a machine.toml could not be read (a warning, then the defaults). With no host slots (sizing 0, `shared_host_slots = "off"`, or an unusable directory) `pools` is empty and `free` is 1 less the tickets in flight, so a host with `GREENGATE_HOST_SLOTS=0` drives one ticket at a time. The programme skill's driver reads `free` at step 2 instead of "3 minus its sessions, capped by `greengate slots`", so a host whose cap is not 3 gets its own number.

## v0.100.0

Release notes now live in one file per pull request, so sibling PRs and a
release no longer conflict in `CHANGELOG.md` (drive-only t16: 24 of 26
conflicts in one drive). A change writes `changes/<slug>.md` with `amont
changelog new` (amont 6.3.1) instead of editing `## Unreleased`; the release
commit runs `amont changelog collect <version>`, which folds the fragments
under `## v<version>` in merge order and deletes them. A `warn` pre-push check
in `greengate.conf` (`amont changelog check`) flags a direct edit under
`## Unreleased`; it becomes `block` once every host that pushes here has amont
6.3.1.

A ticket closure no longer edits the map's `## Decisions so far`, so sibling
closures stop conflicting there. `relais programme check` no longer asks for a
`(<id>.md)` line for a closed ticket (it still asks for its `## Resolution`),
and `relais programme show` ends with a `Decisions` section built from the
closed tickets' Resolutions: the `gist: <line>` line, else the first line after
`decided-by:`. `show --json` gains `decisions` and `map_notes`. Hand-written
lines stay valid and are listed under Map notes. A repository on relais v0.99.0
or older still needs the line.

`relais programme launch <slug> <id>` starts a ticket a programme driver
claimed as an independent headless Claude Code session (programme
drive-only t05). The ticket's live claim must be the driver's `work` claim
(`--driver`, else the environment's session id); otherwise it exits 3 and
starts nothing. The claim is handed to a fresh session id before the start,
so a driver that clears or ends leaves the ticket held. It then runs `claude
-p <brief> --session-id <id> --output-format json -n <slug>/<id>` in the
map's repository, in its own session and process group, with
`--permission-mode bypassPermissions` unless `--permission-mode` says
otherwise and `--model` passed through. The child keeps auth and provider
variables but not the driver's identity variables (`CLAUDECODE`,
`CLAUDE_CODE_SESSION_ID`, `CLAUDE_CODE_CHILD_*`, `CLAUDE_CODE_MESSAGING_*`,
…), and gets `RELAIS_SESSION_ID=<id>` and `RELAIS_DRIVER_SESSION=<driver>`.
The session's result goes to `<state dir>/launches/<id>.json` (mode 0600;
nothing prunes it yet), so a launcher that is killed loses nothing. The
command waits, says `still running` every 5 minutes, then prints the
session's last `DONE <PR>` or `HELD <reason>` line (`--json`: one object),
escape sequences removed. Exit 0 with a report, 1 when the start failed
(the claim is released), 3 when the claim is not the driver's, 4 when the
session ended without a report (it prints the last lines and `claude
--resume <id>`). A claim the session still holds after it ends is released.
The work claim lasts 8 h: a session's own `relais programme claim`, a resume
or a compact refreshes it, and its `prog/<slug>/<id>` branch holds the ticket
regardless. `RELAIS_LAUNCHER` names a program to run instead of `claude`; it
is the test seam the tests use, read from the environment only.

The `programme` skill describes only the driver (drive-only t06, ADR-0092).
The single-ticket steps and the one-ticket `next:` prompt are gone: a request
to work a ticket, say what is next or resume a programme drives the
programme, and every resume line reads `resume <repo> <slug> drive: <ticket
ids>`. The driver starts each claimed ticket with `relais programme launch`
as its own session instead of a background subagent, starts every ready
ticket its capacity allows, and reads the launcher's exit codes. Research,
grilling and prototype sessions land their own Resolution.

## v0.99.0

`relais programme claim` and `next --claim` now ask `greenbelay board
--ticket` (greenbelay 6.20.0) who works the ticket, once, before they take the
programme's lock. A plan on any branch whose front matter carries `ticket:
<map-repo>:<slug>/<id>` holds that ticket like a `prog/<slug>/<id>` branch
does: `claim` exits 3 with `is held by <repo>:<branch>` and the plan, worktree
and age on indented lines, and `next --claim` skips it (and, without `--from`,
counts its programme as occupied). Your own worktree, a plan with the same
`plan-id` as yours (a pointer plan in another repository), the ticket's own
`prog/` branch and a claim you already hold are never counted, and `--steal`
skips the question. The question has one 20 s deadline (`RELAIS_BOARD_TIMEOUT`
in seconds overrides it); at the deadline the board is stopped with SIGTERM,
then SIGKILL. When greenbelay is absent, too old, fails or is late, one line
`relais: could not ask greenbelay board who holds <id>: <why>` is printed on
stderr and the claim goes on. The `programme` skill tells a session to write
the `ticket:` key, and notes the up-to-20 s silence of the first claim.

relais no longer retries `greentopo rules` without `--full` when the first
call exits 2, and no longer raises the `greentopo_too_old` guidance gap: every
greentopo since the rename knows `--full`, so an exit 2 is now reported as the
`exited 2` gap it is. A manifest written by an older relais that carries a
`greentopo_too_old` gap still parses; its cause reads as `unknown`.

## v0.98.0

relais links `greenharness-slots` 6.2 (amont host-slot-admission t15, phase
3). Its reader refuses a bare `GREENHARNESS_HOST_SLOT=held`: a verification
command started under it queues for its own host slot, says so in two lines
on stderr, and leaves a `marker_refused` row with reason `bare`. Only
`held:<lease>` naming a live lease skips the queue, and every holder from
greengate 6.0 and relais 0.96 exports that form. Install greengate 6.2.0 with
this release.

When `greentopo resolve` prints something relais cannot parse, the
`greentopo_tool_failure` block now reads `greentopo resolve exited <n>:
unparseable output: …`, naming the program and its exit code.

## v0.97.0

A verification check `amont run --stamp <gate>` that exits 4 only because its
gates passed under `warn` (greengate's `not stamped: passed under warn`, from
greengate with greengate#566) now counts as a pass: it is not repaired or
retried, and amont answering `absent` for that gate is no stamp gap. Any other
exit 4 (deferred, `warned`, failed under warn, judged nothing) still fails.
The `check_ended` event carries the gate ids in `passed_under_warn`, and the
pane draws such a check as `<label> · exit 4 · passed under warn: <ids>`, not
`FAIL`, once the plugin is reinstalled. (decisions follow-ups f167)

A relais command waiting for a host slot now ends on a stalled line only after
`admission_wait_seconds` without an admission or a change of place (1800 s by
default, never under 300 s), where it ended after 300 s. A run behind a long
holder keeps its place instead of ending `blocked (admission_wait_exhausted)`
and rejoining the back of the line; a dead line still ends it. The stall
reason names the longer window. `GREENHARNESS_SLOT_STALL_S` still overrides
the window as given; to get the old window back, set it to `300`.

That stall reason now says what to do next: run the task again later, or raise `[resources] admission_wait_seconds` above the window
(`GREENHARNESS_SLOT_STALL_S`, when set, wins over it). A
`GREENHARNESS_SLOT_STALL_S` that is not UTF-8 is reported as a bad value
(`stall_window_ignored`), with its bytes, where it was read as unset. (amont
host-slot-admission t36)

## v0.96.1

A relais command waiting for a host slot now belongs to the Claude session
that dispatched its run, not to the run, so that session can move it ahead
with `greengate slot promote <id> --reason …` (greengate 5.2.0 or later), and
no other session can. To find the id, look in `greengate slots` for the
`relais` row whose session starts with the first 8 characters of
`$CLAUDE_CODE_SESSION_ID`. `greengate slots` and the `released` rows of
`waits.jsonl` show that session for relais jobs where they showed the run id;
no host-slot row carries the run id any more, and relais's own
`events.jsonl` still ties each wait to its run. A run started outside a
Claude session keeps the run id and cannot be moved. (amont
host-slot-admission t24)

The programme skill's grilling tickets are worked in rounds: the open
frontier is asked together, each question with its recommended option
first, and facts come from an agent rather than from the person. A session
that reads the skill after the plugin is reinstalled follows this; nothing
in the binary changes.

A greentopo `repo_dir` that exists but cannot be entered (mode 000 or 0400,
or under a parent that cannot be searched) now blocks the run with "greentopo
cannot run in <dir>: permission denied", naming the directory. It used to
end with the launch hint about PATH and `bin`, which pointed at the wrong
cause. (follow-ups f34)

## v0.96.0

relais now exports `GREENHARNESS_HOST_SLOT=held:<lease>`, the id of the host
slot lease a command runs under, instead of the bare `held` (amont
host-slot-admission t15, phase 2): a setup's later steps carry the kept
slot's lease, and under an ancestor's slot the inherited marker passes to the
check unchanged. A run under `[resources] shared_host_slots` holds its lease
in that directory, so a greengate child reading the default one queues there. Install greengate 5.4.0 or later first:
an older greengate child refuses `held:<lease>` and queues behind its own
parent.

## v0.95.0

relais names greentopo in its own code and in the names it stores
(programme topo-spotter-rename t28). A run whose greentopo fails now ends
`blocked (greentopo_tool_failure)`; it was `aval_tool_failure`. The context
manifest writes `tool_versions.greentopo` (was `tool_versions.aval`),
`guidance.greentopo_version` (was `guidance.aval_version`) and the gap cause
`greentopo_too_old` (was `aval_too_old`). Records written before keep their old
strings: a ledger row still reads back with `aval_tool_failure`, and an old
manifest still parses, with no greentopo version and its old gap cause read as
`unknown`. No alias reads the old names. The internal `AvalCli`, `AvalVerdict`,
`run_aval` and the other `aval_*` names are now `Greentopo*`/`greentopo_*`.

## v0.94.0

relais reads the host slot held marker through the slots crate's one reader
(`greenharness-slots` 5.4 and later; amont ADR-0022, amended; programme
host-slot-admission t15). A run skips the host queue only when its
`GREENHARNESS_HOST_SLOT` names a live lease (`held:<lease>`), or is the bare
`held` that greengate and relais still write during the rollout. Any other
value, set by hand or left by a holder that has ended, queues: relais says so
once per run on stderr (when the run first readies a check, whether or not one
then queues) and journals one `marker_refused` row in `waits.jsonl`. The
next release writes `held:<lease>`. The tests now run with host slots off
(`GREENGATE_HOST_SLOTS=0`) instead of a bare marker.

## v0.93.0

`relais learn cycle --json` now prints one JSON object for a cycle that did
not run, on exit 0, instead of the plain `deferred: not idle` and `not due`
lines: `{"outcome":"deferred","reason":"not_idle","agents":<n>}` or
`{"outcome":"deferred","reason":"not_due","detail":…,"next_due":…}`. A report
of a cycle that ran has no `outcome` key. Under `--log` the object is one bare
line in the file. Without `--json` nothing changes. The failure arms of
`learn cycle` (busy, refused, a coordinator of another protocol, a policy that
does not parse), `doctor --json`'s error object and `trust`'s stale-holdout
`code` and `detail` fields now have tests (an-t37).

A first settle the coordinator answers `Unknown` (it restarted, or its lease
lapsed and the entry was forgotten) now writes one `gate_settle_unknown_first`
decision and one stderr line naming the dispatch and the cost; it stays
confirmed, books nothing and is not asked again, and a retry's `Unknown` stays
the only `gate_settle_unconfirmed`. `relais counter` does not read it: its
inputs, `coordinator.log` and the ledger, hold neither a run's decisions nor
its stderr (`docs/shared-state.md`).

A new `relais counter [--days N] [--json]` reads the shared day counter: per
UTC day (today included, default 7, at most 31) the counter's figure, this
node's ledger sum, the spend the coordinator dropped (summed from the
`(dropped_micros=<n>)` token of `coordinator.log` and `coordinator.log.1` by
each line's stamp), the settles still waiting and a `check` word, so the 5%
check of `docs/shared-state.md` is one run instead of a log search. It reads
only, exits 0 whenever it read, and follows the `--json` error contract.
The counter lines now say `relais counter` shows this node's side. For the
closed shared-state client: `SharedState` gains a required method,
`spent_between(from, to)` (the counter's booking in `[from, to)`, `None`
exactly when `daily_spent` is `None`, bounds checked first), and
`conformance::run_all` runs two new cases, `a_counter_range_is_checked` and
`a_counter_adds_up`; `coordinator::stamped` is now public.
On Windows the `relais` binary now asks the linker for an 8 MiB main-thread stack (the other platforms' size): with one more subcommand the 1 MiB default overflowed while parsing the command line.

Each new `home_drift` record now says why the file changed: by a known
writer (Claude Code's plugin refresh of `installed_plugins.json` and
`known_marketplaces.json`, git's branch tracking in the repository's
`.git/config`), by a tool call of the run's own worker (the tool and the
agent), or unexplained. The warning at the end of `relais run`, and
`status` and `explain`, list the unexplained drifts first, then the
worker-named ones, then one count line per known writer. An old record
prints as it did.

A verification command waits for a host slot through greengate's one wait
loop (`greenharness-slots` 5.5, `wait_in_line_paced`; amont ADR-0022)
instead of relais's own copy of it: the stall rule, the poll-failure count and
the journal rows are unchanged, and relais still heartbeats its lease, charges
its budgets and honours a cancel between polls. `greenharness-slots` 5.5 is now
the minimum. `procs::load_average` is gone; read `greenharness_slots::load1`
(programme relais-modularise t05).

## v0.92.0

**Breaking: the old name `aval` is gone.** `[integrations] greentopo` is the
only key for the decisions tool. A `relais.toml` that still says `aval =`
(in any spelling) is refused with `[integrations] aval is no longer read:
rename the key aval to greentopo and keep its value`, so rename that one
line before upgrading (or remove it, when `greentopo` is already set).
relais only spawns `greentopo` (or the `bin` you declare): with only `aval`
installed, greentopo is reported as not installed. The policy now records
the key as `greentopo`, so every policy's authority hash moves once: a
repository trusted once (`[trust_repos]`) stays trusted and warns once that
its integrations changed; a legacy exact grant (`[trust."<key>"]`) must be
granted again.

**Breaking for scripts:** `relais init --detect --json` reports the
proposed key as `integrations.greentopo`; the `integrations.aval` field is
gone.

## v0.91.0

`relais programme check` now reports two tickets in one programme directory
whose ids share a leading `<letters><digits>` prefix (`f12-a.md` and
`f12-b.md`), and names the next free number. The new `--with-ref <ref>` flag
also counts the tickets `<ref>` added since the merge-base, so a branch is
refused an id the ref already took.

## v0.90.0

relais now says greentopo wherever it names the decisions tool: run gaps
and blockers (`greentopo exit 3`, `greentopo: not installed, decision keys …
not checked`, `greentopo contradiction on …`), `relais doctor`'s integration
line, and the worker and reviewer prompts, which point at the
`greentopo_rule` MCP tool (the worker's also at `greentopo rule <id>`).
`greentopo = "required"`
is the documented `[integrations]` key; `aval` is still read as the same
key (and the old binary still spawned when greentopo is absent), so no trust
grant moves. relais's own gates moved from adr-lint to greenspotter: nothing
in this repository runs `adr-lint` any more. The fleet decisions pack
embedded in the binary is now the `greentopo:`-keyed one, so the fleet
fallback (a repository with no corpus of its own) needs greentopo; aval
1.12 cannot read it. The worker and reviewer agents already held only
`mcp__greentopo__greentopo_rule`, so the prompts' pointer to `aval_rule`
named a tool they did not have: this fixes it.

Under `--json`, a failure that is not a refusal now prints the same
`{"error","exit"}` object on stdout that a refusal does, from `decide`,
`feedback`, `report`, `learn cycle`, `doctor` and `trust` alike; `report` and
`learn cycle` printed nothing on stdout before. The stderr line and the exit
code are unchanged, and without `--json` stdout stays empty.

A run's setup now takes one host slot and keeps it for all its steps. Before,
each step (`make toolchain`, `yarn install`, …) went back to the tail of
greengate's line, so under load a setup waited again at every step and could
end `admission_wait_exhausted`. Each later step relabels the same holder record,
and the journal shows one `admitted` and one `released` row per setup. The run
never waits on the coordinator while it keeps the slot: when a step is queued
there, or the coordinator cannot be reached, the slot is given back first, and
a `kept_slot_given_back` decision says why. A reused slot emits
`host_slot_kept`.

`relais trust show` and the plugin's consent card now name where a grant
lives: under `shared_state = "external"` they say the shared primary instead
of `machine.toml`. `trust show --json` gains `recorded_on`, the same value
`trust grant --json` has. `trust grant` takes the place from the state it
built, not from a second read of `machine.toml`.

A first settle that the coordinator answers `Unknown` is now pinned as
confirmed: only a retry's `Unknown` records `gate_settle_unconfirmed`, so a
later change cannot turn every first `Unknown` into an unconfirmed settle.
Tests only, no behaviour change.

## v0.89.0

A failed renewal of a kept handoff (the claim file cannot be rewritten) is
now pinned: the node gives the shared hold back and returns the claim error,
the file keeps its old hold end, and a failed write leaves a `refresh` line in
the claims log for a renewal that did not happen. Tests only, no behaviour
change.

Every relais command now builds its shared state once: `relais report`,
`doctor`, `trust grant`, `install` and `learn cycle` each built two or three,
and now hand one instance to every step, as `run` and `dataset replay`
already did. A test counts the builds per command in the sources. A single
node (`LocalState`) is unchanged.

The home fingerprint no longer warns when greengate records a trust or its
known identity in the shared `.git/config`: the `trusted` and `knownIdentity`
keys of its `[greengate]` section are left out of the hash. Any other change to
that file, other `greengate.*` keys included, still warns.

When the directory aval would run in is missing, a regular file or cannot
be inspected, the decision lookup now fails with `aval cannot run in <dir>: it
is not a directory or does not exist`. Before, it got the launch hint that
pointed at PATH and `bin` (follow-up f32, #616).

What the shared-state commands print follows one rule: stdout carries what
the command did (its sentence, or under `--json` one object), stderr carries
every refusal, warning and failure as one line, under `--json` too.
`relais decide --json` and `relais feedback --json` now also print a refusal
on stderr (`relais decide: …`); the object on stdout is unchanged, and a
`--json` approval that wrote no receipt says so on stderr as well, now
prefixed `relais decide:`. The held-grant refusal now reads "another answer
holds run R's decision (it may already be recorded)", and a held salvage
prints the command to run again and says that `relais status` cannot show
another node's salvage. The installer's "session routing is on" and
"automatic promotion is on" notices move to stderr. `relais trust grant`
under `shared_state = "external"` says the grant was recorded on the shared
primary, and `--json` adds `recorded_on` (`machine_settings` or
`shared_primary`). The coordinator's drop lines say how short the shared
counter is, and they and a run's unbooked-cost line say, instead of "check
the shared primary", that no relais command reads the primary yet;
`docs/shared-state.md` gains "Where to look": the coordinator log is
`coordinator.log` in the state directory (kept once as `coordinator.log.1`),
and `seat settles: dropped` is the line to search for.

## v0.88.0

A run whose settle the coordinator did not answer tries it once more after
about a second (`relais: dispatch <id>: the coordinator did not answer the
settle (…); trying once more in <n> ms`), so a lost answer no longer leaves
the shared counter holding the reservation; a refusal is not retried, and a
retry that finds no dispatch writes a `gate_settle_unconfirmed` decision.
The end of such a run can now wait up to about 61 s on a coordinator that
hangs. The coordinator's
lines for a refused and a capped settle end `(dropped_micros=<n>)`, and
`docs/shared-state.md` names each spend path the counter still misses with
its ceiling.

A retried handoff reservation keeps its shared hold when the claim file
already holds it: `node::reserve_handoff` and `reserve_in_empty_programme` no
longer give the shared lease back then, and the claim file's hold end moves
with the re-granted lease. The shared-state conformance suite gains
`a_handoff_whose_claim_file_exists_keeps_its_shared_hold` (in `run_all`) and
`a_primary_ends_a_reservation_hold_from_its_last_grant` (in
`run_all_with_clock`: a primary's hold ends `HANDOFF_HOLD_SECS` after the
holder's last grant, not the first). relais-fabric runs both at its next
relais pin bump.

Every settle now feeds the shared spend counter, and the ledger floor in the
daily spend check is gone: with an external shared state the day is the
counter alone. A run with no coordinator books its cost through a seat of
its own, a dispatch whose reserve failed after launch is booked when it
settles, and the settles that waited for the primary are kept in
`seat-settles.json` beside the ledger across a coordinator restart (owner
only; a settle waiting more than 24 h or beyond the newest 500 is dropped
with one line). The shared-state conformance suite gains
`a_settle_may_exceed_its_reservation`: a client must book a settle above its
reservation. A single node (`LocalState`) is unchanged. What still misses the
counter, and the rollback if it matters, is in `docs/shared-state.md`.

`relais dataset replay` builds its `SharedState` once and reads the effort bounds, the machine settings and the prices through it, as `relais run` does. Nothing changes for one node.

- `relais decide --answer salvaged` now asks the shared half for the decision
  grant before it records the salvage, as every other answer does. A grant held
  elsewhere is exit 3 with one line whose next step says to run the same
  salvage again unless `relais status` shows the salvage already recorded. A
  salvage so refused records nothing. The line about an unknown containment
  now follows a recorded salvage and reads "recorded it as unknown". Under
  `shared_state = "external"` with no client a salvage exits 3 like the other
  answers (it recorded the salvage before). Nothing changes for one node.

The shipped worker and reviewer agents list `mcp__greentopo__greentopo_*` tools instead of `mcp__aval__aval_*`, because the MCP server is registered as `greentopo` (programme topo-spotter-rename t16, #609). The plugin's agent files change, so the plugin needs a reinstall, and the agents the installer writes under `~/.claude/agents` (`relais-implementation`, `relais-review`) change the same way at the next install.

## v0.87.0

The machine settings are written through `SharedState` as they are read.
`relais trust grant`, the learning envelope and its off switch, the routing
envelope and its off switch, and the two "record when absent" writes of
`relais install` call the new `write_settings(writer, edit)`, which takes
plain values (`SettingsEdit`) and answers what changed (`SettingsWrite`).
Only an operator principal may write settings: a node or a task is refused
(`SharedStateError::Refused`) with nothing changed, on every
implementation. Nothing changes for one node: `LocalState` makes the same
locked, atomic edit of `machine.toml` as before, with the same messages. With
`shared_state = "external"` and no client linked, these commands now exit 3
instead of writing a file nobody reads. The path-based writers in
`trust.rs`, `learn/envelope.rs` and `router/mod.rs` are crate-private in
this one release, with no deprecated step: nothing outside this repository
calls them and no external client is linked yet. A
client adds `write_settings` (and `SharedStateError::SettingsWrite` is the
local writer's error) and runs `conformance::run_settings_writes`.

When aval cannot be launched, the hint now follows where its program came
from. A `bin` declared under `[integrations]` is named as the thing to
check, with no mention of PATH; `greentopo` found on PATH keeps "check that
it runs, or set `bin`"; the `aval` fallback also says to install greentopo.

- `relais decide` approve, reject and the other plain answers, and the
  approval of a stopped review, now ask the shared half for the decision
  grant before they write, as the revise answer already did. When another
  answerer holds it, the answer is refused with `relais decide: the decision
  of run R is being answered elsewhere: check `relais status R`, then answer
  again if it is still open (the other answer holds it for up to 10 minutes)`
  and exit 3 (under `--json`, `{"error": ..., "exit": 3}` on stdout and
  nothing on stderr). A repeat on an answered stopped review asks no grant and
  stays exit 0. `relais feedback` answers no decision and takes no grant.
  `salvaged` still closes a decision without it. Nothing else changes for a
  single node.
- Breaking, for a caller of `relais decide`'s exit status: a revise refused
  because another answerer holds the decision now exits 3 (it exited 1), and
  under `shared_state = "external"` with no client the approve, reject and
  other plain answers (`abandon` and `decided` included), the revise answer
  and the stopped-review approve exit 3 (they exited 0), as `relais run`
  refuses there. `salvaged`, a refused argument, an unknown run and a run not
  waiting on a person are unchanged.

## v0.86.0

A worker's `pkill -f <worktree path>` no longer reaches its own relais
driver. The plugin's run tool now asks `relais native contract --relative`
for the saved contract and starts `relais run --task` with
`.relais/tasks/<hash>.json`, or `../` steps up to it from a subdirectory.
The driver's command line therefore names no worktree directory. On
2026-11-25 such a pattern ended a run `interrupted` while its worker kept
editing. The worker's rules now also say to stop only a process it started,
by the pid it recorded (`$!`), and never by a pattern (`pkill`, `killall`,
`pgrep -f`, `ps | grep`) or with `kill 0` or `kill -1`. A successor
contract that `decide` saves keeps its absolute path.

## v0.85.0

relais spawns `greentopo` wherever it spawned `aval`: the binary is
`greentopo` when it is on `PATH`, else `aval`, chosen once by each reader
of a run (the decision resolver, preflight's gaps and version); a
declared `bin` still wins, and an installed `greentopo` that fails never
falls back to `aval` (a dangling `greentopo` link is chosen, and fails). The
context pack records the version of the binary the run spawns, and `relais
doctor` names it. `relais init`, with or without `--detect`, now writes
`greentopo =` in `[integrations]`. v0.82.0 is the reader floor for that key: an older relais
refuses it as an unknown field.

Breaking: `relais programme next --from` exits 22 (park), not 0, when its
programme has nothing ready, and exits 1 when that programme's lock stays
busy. A caller that expected exit 0 with another programme's ticket must
read the park.

`relais programme next --from <repo>:<slug>` never picks a ticket of another
programme (ADR-0084). Before, when the `--from` programme had nothing ready, it
picked the first ticket of a programme with nothing held, so a `/clear` relay
could resume a session on work nobody chose. Now it parks (exit 22). The first
line stays `parked: next due <date>` or `parked: nothing due`, and that date
comes from the `--from` programme only. Then come
`ready elsewhere: <repo>:<slug> (<n> ready)` lines naming the programmes the
person may start. With `--json`, the park also carries `elsewhere` and
`elsewhere_partial`. A `--from` lock that stays busy exits 1 with the `next:`
retry, as `claim` does, instead of falling through to another programme. With
`--from`, another programme that fails to load no longer blocks the park: it is
left out of the list, and the park says so on stderr. Without `--from`, `next`
chooses as before. The programme skill parks on an exhausted programme, names
those programmes for the person, and closes its ticket through `next`. These
skill changes take effect after the plugin is reinstalled.

## v0.84.0

The `SharedState` conformance suite holds a client to the retry rule of a
handoff reservation. `run_all` gains
`a_handoff_retried_by_its_holder_is_reserved_again`: a reservation retried
by its own holder is reserved again, and another holder's is refused while
it lasts. `run_all_with_clock`, which every primary must run, gains
`a_primary_refuses_another_holders_reservation`: the refusal is `Held`,
naming the reserver. relais-fabric runs both at its next relais pin bump;
a client that answers `Held` to its own holder's retry, or grants another
holder, now fails the suite.

The Claude Code plugin keeps denying the model's `TaskStop` or `SendMessage` of
a relais worker when Claude Code's agent list cannot be read: before, a list
that failed let the call through to the worker. Takes effect after the plugin
is reinstalled.

The Claude Code plugin settles a native worker that answered but is still
listed running 5 s later, held open by its own background shell: it stops the
agent, confirms the stop with a listing taken after the stop's answer, and
reports `stopped` `completed` with the kept answer and a `relais plugin: …`
note, so the attempt is snapshotted and verified instead of ending `killed` at
the wall time. Takes effect after the plugin is reinstalled.

`mcp__relais__cancel` of a run that has already ended (or whose driver is gone)
now also stops the agents that run's dispatches bound and that still run, with
one reply line each after relais's own line (`stop sent to agent …`, `could not
stop agent …`, or a late or unknown case). A worker that outlives its driver can
be stopped from the session. The model's `TaskStop` of a relais agent stays
denied, and the deny names the run to cancel. Takes effect after the plugin is
reinstalled.

A session a `/clear` or `/resume` starts routes on its own state. The plugin
files its router rows under the new session id, not the cleared one's;
the first prompt after the clear, which a relay plugin submits, is
classified like a typed one, so it opens the routing task; and a launch
made while the router-state is still loading waits for it, at most the
classifier's 2 s within the hook budget. Before, a pinned reviewer launched
right after a relay could be table-routed (follow-up f20). A router-state
read that fails now leaves one line per failure streak (a toast when no run
exists yet) with the command to reproduce it, and a final observation
flush that fails at the session's end is reported at the next start,
instead of routing going dark with no word.

## v0.83.0

relais spawns `greenspotter` (0.20.0 or later) where it spawned `adr-lint`, reads
only `greenspotter.candidates/1`, and writes `greenspotter.ruling/1` lines to
`rulings.jsonl`. `RELAIS_ADR_LINT` is removed with no alias: set
`RELAIS_GREENSPOTTER` to name another program. Rulings written as
`adr-lint.ruling/1` stay in old ledgers as history. Install greenspotter
before upgrading; without it a review runs with a candidates gap.

- The coordinator's seats go through `relais::shared_state` (an-t17). The
  daemon builds the implementation at start (`external` without a client
  exits 3 before anything is bound) and mirrors every agent dispatch that
  holds a seat into it: `acquire_seat` with a reservation of the dispatch's
  `reserve_micros`, `renew_seat` every reconcile tick (15 s), `release_seat`
  when the seat is freed and `settle_spend` when the dispatch settles, so a
  shared primary's spend counter has a writer. A refused or unreachable
  shared seat is answered `Queued` (the runner and the hook poll it within
  their admission wait); a slice too small for the reservation is `Refused
  (budget_exceeded)`. The daemon writes one stderr line per change of a
  seat's shared state. The holder is the host's name. `Coordinator::start`
  and `run_daemon` take the shared state and the holder. With `LocalState`
  every seat is granted, so a single node answers as before.

A queue that still moves no longer blocks a run. A heavy command waiting for
a host slot keeps waiting past `admission_wait_seconds` while the line moves
(an admission or a change of place within 300 s, `GREENHARNESS_SLOT_STALL_S`
to change it); the time past the budget counts toward the total only, so the
run is not blocked `admission_wait_exhausted` right after a grant. A line
that makes no progress for the window still ends the run that way, at any
point of the budget, and its `waits.jsonl` row carries `"end":"stalled"`; a
line that cannot be read three polls in a row ends it too (`"end":"io_error"`)
instead of running the command unqueued. A grant after an overrun says how long
it was (`admission_overrun`). The coordinator's own queue keeps
the old budget. It builds on `greenharness-slots` 5 (greengate 5.0.0); the
decision is ADR-0015.

A pinned subagent's decision row now records the model the call ran, not
the pin. `router-state` serves `pin_sources` (`own`, `preferred`, `machine`)
beside `pins`, and the plugin records the call's `model`, else the agent's own
`model:`, else the session's model, which it reads after the spawn has
started. Rows written before, and rows from a plugin older than this one,
keep the pin's value (`opus`, or `inherit` for a machine pin). The plugin
half needs the relais plugin reinstalled.

## v0.82.0

relais.toml reads `[integrations] greentopo`, the new name of aval. It declares
the same dependency as `aval`, so the topo-spotter-rename fleet sweep can
rename the key. Setting both keys is refused with `set only one of
[integrations] aval and greentopo; remove the aval line`. The binary relais
spawns is still `aval` (set `bin = "greentopo"` to use the new one), and a
relais older than this release refuses `greentopo` as an unknown field, so
upgrade every host before swept repositories land.

A carried check reads tidier. The pane draws the passes carried from an
earlier attempt as one row, `carried 5 from attempt1 (a, b, c +2 more)`, before
the re-run check's output, so a short pane keeps that output. `relais report`
prints `make: 1 carried` with no timings, which are the source attempt's.

- `relais rollback` and the learning cycle's automatic promote and rollback
  now go through the same compare-and-set as `relais promote`, under one
  lock beside the registry's pointers. A promote and a rollback judged
  against the same artifact can no longer both land: the one that loses
  changes nothing. `relais rollback` then exits 3 with `relais rollback:
  another promotion made X active while this ran; nothing changed — run
  `relais rollback` again if X should go`; the cycle notes `rollback of A
  wanted (...) but X is active now; nothing changed, the next cycle judges
  X`, or withholds its promote (`promotion of B withheld: X is active now,
  not A; the shared pointer was not moved`) and waits for `relais promote
  B`. A lock another
  relais process held past 2 s is refused the same way, `relais promote`
  included (exit 3, where it used to exit 1). Under `relais rollback
  --json` a lost race or a refusal is also said on stderr beside the
  document; a shared pointer this node cannot follow is refused with a
  sentence that names the artifact, and the cycle then sets no promote
  hint.
- Breaking, for a client of `relais::shared_state`: the trait gains
  `reserve_handoff`, `renew_tickets` and `release_tickets`, which
  `relais programme next --claim` and the session hooks (a resumed
  `SessionStart`, `SessionEnd`) now go through, and `conformance::run_all`
  gains `a_rollback_compares_first` and
  `a_session_gives_back_its_work_and_keeps_its_handoff`. In the library,
  `learn::cycle` gains a `PointerWrites` trait (`CycleInputs.pointers`;
  `roll_back_active` takes it and the judged artifact) and
  `programme::claim` a `Reservations` trait (`next` takes one), both
  implemented by `shared_state::node` (`NodePointers`, `NodeReservations`);
  `hook::respond::handle` takes a `SharedClaims`; `router::router_state`
  and `capture_policy` take the machine settings (`router::read_machine` is
  gone). Nothing changes for a
  single node.
- Under `shared_state = "external"` with no client, `relais hook` still
  answers as before and exits 0; on a resumed `SessionStart` and on
  `SessionEnd` it updates the claim files and says so in one stderr line.

## v0.81.0

- A session started by a `/clear` relay now holds the ticket its
  predecessor handed off. The new `relais programme adopt --previous <old>`
  takes every live `handoff` claim of `<old>` over as this session's
  `work`, as `relais programme claim` would, and the plugin runs it at each
  `/clear`. Before, a relayed session whose agent never ran `claim` left its
  ticket unheld once the 2 h handoff hold ran out, and another session's
  `next --claim` handed it out while the first still worked it (follow-ups
  f12). `adopt` writes one line per ticket on stderr and nothing on stdout,
  and exits 0 when every ticket was taken, is held by another session or
  can never be (closed, gone, its repository gone or another
  repository's), 1 when a lock stayed
  held or a programme or the store could not be read, and 2 on a usage
  error. `relais programme claim` prints what it printed
  before.
- The unpriced-model messages name the price table the way machine.toml
  writes it: `<model> has no [[pricing.models]] entry` (the runner, the
  `native_unpriced` refusal and the plugin's cost line) and `no
  [[pricing.models]] entry for:` (`relais report`), so the header can be
  pasted as is. A script that matched the single-bracket text must match
  the double-bracket form.
- Breaking, for a library caller building a `RunConfig`: it carries a
  `shared_state: &dyn SharedState`, and the runner's
  daily spend check and its two automatic settles (scope widening and
  timed-out verify) go through it: the ceiling reads the larger of the
  global counter and this node's ledger, and a settle answers the decision
  once through the shared half. A shared read that fails stops the run
  before dispatch; a settle another node already answered leaves the
  decision to that node, with a step line carrying the refusal. Nothing changes for a
  single node: `LocalState` keeps no counter and grants every answer.
  Library callers building a `RunConfig` add the field.
- Breaking, for a client of `relais::shared_state`: the error and grant types
  are settled before a closed client is built. `SharedStateError` no longer
  has `Lock`, `Ledger`, `Claim`, `Registry` or `Compensation`; the `node`
  functions return the new `relais::shared_state::node::NodeError` instead
  (`Shared(SharedStateError)`, `Lock`, `Ledger`, `Claim`, `Registry`,
  `Compensation`), so a client implements the trait with
  `SharedStateError` alone. `DecisionGrant::AlreadyAnswered` is now
  `HeldElsewhere`. The trait states that a held decision grant lapses after
  `DECISION_GRANT_TTL_SECS` (10 minutes), and `conformance::run_all_with_clock`
  runs the new `a_decision_grant_lapses` check for an implementation with an
  injectable clock. Nothing changes for a single node: every command prints
  what it printed before.

- `relais::shared_state::SharedState` takes and answers plain values only:
  no `Ledger`, claim `Store`, `Registry`, `EvaluatedArtifact`, pid-probe
  callback or borrowed request is left in its signatures, so a closed
  client can carry each call to a primary on another node. The local write
  moved to `relais::shared_state::node` (one function per operation: shared
  half first, then the node's ledger, claim file or pointer file, then one
  release when the local step refuses). New trait methods `grant_ticket`,
  `release_ticket`, `release_intent` (was `release_claim`),
  `answer_decision` and `release_decision` (was
  `resolve_decision_with_intent`), and an error variant `Compensation` (now
  `node::NodeError::Compensation`, see the entry above).
  Nothing changes for a single node: `LocalState` grants or lets the node
  decide, and every command prints what it printed before. The trait is
  still unstable; a client pins the exact version.
- A run that ends `blocked (env_missing)` because its worker claimed a
  blockage keeps the tree the worker left as the attempt's candidate, when it
  changed: the message ends with `candidate {run: …, index: …}`, and a
  `kind: verify` run (or `from_candidate`) finds it. Before, the tree was only
  exported as `candidate-final.patch`, and `verify` answered
  `candidate_missing`.
- `Ledger::router_correction_charges` now returns `CorrectionCharges`. Its
  `skipped_candidates` counts the candidate tasks whose end time or files do
  not parse. `CorrectionCharge`'s `charged` and `legacy` become one `read:
  ChargeRead` field: `Charged(tasks)`, `Legacy` (files that parse but are
  empty), or `Unparsed` (a time or files that do not parse, which used to read
  as legacy).
- The session router treats an agent definition's `preferred-model:` as a
  pin when the definition says `model: inherit` (or names no model): such a
  spawn is never re-routed, so a reviewer launched with `model: "opus"` runs
  on Opus, and a `model-fallback:` relaunch with no model runs on the
  session's model. Its `router_decisions` row records the preferred model,
  not necessarily the one that ran. Pinned spawns add no exploration draws
  and count on the parent task. The pins load when a session's router state
  is read: start, `/clear` or resume.

## v0.80.0

- A correction now records the files it touched. The plugin keeps, for each
  correction in a task, the files edited after it, and sends the same
  `correction` reassess row again (same `at`) when the task ends, with those
  files hashed; relais stores the union of every send. Correction rows written
  before this keep `files: []`.
- Ended task records carry `outcome_uncorrected`, the outcome the task would
  have had without its corrections (`null` for a task that was
  `/relais-flag`ged), stored in `router_tasks.outcome_uncorrected` (ledger
  schema v50, an added nullable column; the first value from an ended record is
  kept). The plugin sends it only to a relais whose `router-state` lists it in
  `accepts`.
- `Ledger::router_correction_charges` and `corrections_charged_away` decide,
  when the ledger is read, which task a correction is charged to: an earlier
  main task, in any session, that ended verified or accepted within 24 hours
  before it and shares a file with it. A task whose every correction is
  charged elsewhere, and that was never flagged, counts for gate 2 with its
  `outcome_uncorrected` (session-router plan §5). The router gates that read it
  come later.

Reinstall the plugin after upgrading (`relais install --claude --user
--write`, then `relais coordinator stop`): only the new plugin sends
correction files and `outcome_uncorrected`.

## v0.79.0

- The `relais-review` agent that `relais install` writes for Claude says
  `model: inherit` and `preferred-model: opus` (was `model: opus`), so it can
  fall back to the session's model when Opus is unavailable. Launch it with
  `model: "opus"`. Without greenbelay's `agent-preferred-model` rule nothing
  holds a launch to that preference, and a launch without a model runs on the
  session model. An installed file you edited is kept and reported, not
  overwritten.
- New public `relais::shared_state` module: a `SharedState` trait over the
  operations several nodes would have to agree on (machine settings, daily
  spend, seats, programme-ticket and successor-intent claims, decision
  answers, the learned registry's pointer, schema announce, a publish sink),
  with `LocalState`, today's single-node behaviour, as the default. The
  machine settings read, `relais programme claim`, successor-intent claims
  and releases, `relais decide`'s answers with an intent and `relais
  promote` now go through it; a single node sees no change. The
  trait is unstable until a closed client consumes it. A `conformance` cargo
  feature exports the suite such a client must pass. See
  `docs/shared-state.md`.
- `machine.toml` accepts a top-level `shared_state = "local"` (the default)
  or `"external"`. `external` needs a relais build with a shared-state client;
  this public build has none, so the commands that use the seam refuse with
  exit 3 and `relais doctor` reports a failing `shared_state` finding. A relais
  older than this release refuses a `machine.toml` that sets the key.
- `relais promote` now refuses (`cas_conflict`) when another promotion moved
  the active pointer between its read and its swap, instead of silently
  overwriting it; the two take a lock beside the pointer files.

## v0.78.0

- A repair or an escalation that returns the sha the previous attempt verified
  no longer re-runs every check: relais runs again the commands up to the last
  one that failed there (with the profile's setup) and carries the passes after
  it, marked `carried_from` in the receipt and in `check_timings` (ledger schema
  v49, an added nullable column), announced by a new `check_carried` event the
  pane draws as `carried from attempt1`, and counted apart as `(carried)` in
  `relais report`. In-place runs, a changed sha, a changed profile and holdouts
  and reviews are never carried; an in-place run says why in a
  `checks_not_carried` decision. `relais report --json` check timings gain a
  `carried` field. `cached: true` means the outcome was not run in this
  verification, either a base reuse (`carried: false`) or a carry
  (`carried: true`): count base reuses as `cached && !carried`.
- relais's host-slot lines in `waits.jsonl` say how busy the host was and how
  long relais held a slot: wait lines carry `holders` and `holder_jobs`, and
  every slot lease relais drops appends one `"outcome":"released"` line with
  `granted_ms` and `held_ms`, its session the run id. This comes from
  greenharness-slots 4.13, now the required version; amont's
  `docs/host-slots.md` ("The journal") says how to read them.
- The plugin's revert rows hash the files they revert: paths resolve against
  the command's own directory (`cd`, subshells, `git -C`), unexpanded `$`
  words are skipped, `.` expands to the task's files, and `git revert` reads
  its files from `git show`. A failed revert lookup keeps the batch.
- The plugin's file hashes are scoped to a repository.

## v0.77.0

- `relais report`'s session routing no longer blanks an arm's cost per
  completed task because one session used an unpriced model: such sessions are
  left out of the arm's cost, its denominator and its interval, and listed
  with the full model ids to price in `[pricing.models]`; an arm where no
  session prices still reads unknown. The figure moved to its own line under
  the arm line. JSON arms gain `excluded_sessions` and `priced_completed`.
- A question task's own `answered` outcome (`outcome_source = own`, never a
  backfilled one) now counts as a positive strong outcome in the exploration
  strata and the stop rule, so main-session question strata can accumulate
  evidence. The rule is `ROUTER_LABEL_POLICY_VERSION` 2, printed in the
  exploration header and as `session_routing.exploration.label_policy_version`
  (report schema 20). `is_completed`, rank and the ledger schema are
  unchanged.
- The programme skill can drive an approved programme to its end (ADR-0080).
  Its new "Drive a programme" section has one session claim every ready
  ticket it can start (at most 3, within `greengate slots`), start one agent
  per ticket that plans, reviews and merges its own work, and close what they
  report, so on A→B, A→D, B→C, D→C the tickets B and D run together. The
  person approves the programme once and no ticket plan again; agents decide
  grilling and prototype tickets with their recommendation, reopenably. At
  each wave boundary the driver merges its Handoff and ends with
  ``safe to /clear; next: `resume <repo> <slug> drive: <ids>` ``, which the
  clear-relay acts on. A session that is not a driver still works one
  ticket, research fanned out excepted.

## v0.76.0

- A trial whose run ran out of budget now settles by the cause. Running
  out of attempts, or of the work budget with the host awake, is the arm's
  failure: `rejected`, counted in the typed-research streak and the
  validity floor. A spend, admission, total or repair-floor stop, or work
  lost to a host sleep of a minute or more, stays `errored`. This applies
  to recipe revisions first trialled from this release; older ones keep
  every budget stop `errored`. A `budget_exhausted (wall_clock)` stop now
  says whether the host slept ("host suspended 38 min") or the run spent
  it, and its evidence carries `suspended_ms`. A decomposed run's package
  stop capped by the root's total now ends `budget_exhausted (total)`, not
  `wall_clock`. The exit code stays 5. For a revision first trialled from
  this release, a script reading `relais dataset replay`'s end line sees
  `outcome=rejected` for an attempts stop or a work stop with the host
  awake, where it used to read `outcome=errored`.
- At the end of `relais run`, a home drift record that cannot be read is
  now named under the same `relais run: warning:` prefix as the drifts
  themselves. The line printed when no home directory resolves is split in
  two, the problem then the fix, each under 80 columns.
- The home fingerprint no longer reads a file over 1 MiB: such a file in
  `[fingerprint] extra_paths` is recorded by its size, modification time
  and mode, so a large file costs one `stat`, and touching it without
  changing its content shows as `modified`. `home_drift` records now hold
  the absolute path; `relais run`, `status` and `explain` print `~/…` for
  a path under the current home. Records an older relais wrote print as
  before.

## v0.75.0

- `relais decide <run> approve` on a run that stopped `needs_review` for
  `review_findings` now seals a receipt, as an approval of an over-budget
  or unavailable review already did. The run saves a verification snapshot
  before it stops (never when the findings go to a repair attempt), and the
  receipt keeps the findings in a new `review: findings` record around the
  review that found them. A relais binary older than this one cannot read
  such a receipt; relais reads only its own ledger, so upgrade every relais
  that shares the state directory together. `relais dataset replay` can then replay such a
  run; its dry run prints `source settled by: decision (review_findings)` or
  `source settled by: runner`, and a source with no receipt is refused with
  `(source settled by: none)` and a `next:` line.
- An approval that resolves a run without writing a receipt (no snapshot
  was saved) now says so: `no receipt written: no verification snapshot for
  this <stop reason> stop` on stderr, exit 0; under `--json`, `"receipt":
  null` and `"receipt_skipped": "<stop reason>"`.
- The typed-research gate has a validity floor (ADR-0006, amended): at its
  15th qualifying trial at least 80% of the arm's settled trials must be
  valid, counting every errored trial of the arm. Below that the revision
  is held, which `recipe evaluate` and `recipe promote` print as `held: q/s
  valid (p%), below the 80% floor; needs n more valid trials` with a
  `next:` line, exit 3; it passes at the first later point that reaches
  80%, and a pass is final. A pending trial is a barrier the gate waits on
  (`waiting on trial <id> (pending since <date>)`). Revisions first
  trialled before this release keep the bar they started under.
- A `relais dataset replay` whose arm run fails with a runner error now
  records one `errored` trial instead of none, so the floor sees it. A
  replay's trial is now written already settled, in one transaction, so an
  interrupted replay never leaves a pending trial the gate would wait on.

## v0.74.0

- The relais pane now keeps the whole pre-clear tail: the last 2000
  characters of the ended conversation, with the oldest message cut from its
  front to fill the budget. Long lines are no longer cut at 240 characters or
  12 rows. Tool turns and many short messages no longer push an older long
  answer out. When the pane is too short, the end of the last answer always
  shows, under `… N earlier rows`, and the header gets `[ open ]` beside
  `[ hide ]`. `[ open ]` shows every tail row in its own view. With the pane
  focused, the arrow keys scroll it (it starts at the top), and `[ back ]`
  returns to the runs. `/relais-status` counts the opens next to the freezes
  and hides.

## v0.73.0

- A run now warns when a watched file in the home directory changed while it
  was active. relais takes a snapshot (hashes only, never contents) of
  `~/.gitconfig`, `$XDG_CONFIG_HOME/git/config`, `~/.claude/settings*.json`,
  the plugin files `installed_plugins.json` and `known_marketplaces.json`,
  `~/.ssh/**` (not `known_hosts*`), `~/.netrc` and the repository's shared
  `.git/config`, at the start and at the end of the run, and records one
  `home_drift` evidence row per file that differs. `relais run` prints the
  warning on stderr; `relais status <run>` and `relais explain <run>` repeat
  it. It is a warning only: it changes no run's state and asks no decision.
  A change by the person during the run shows too.
- `[fingerprint]` in `machine.toml` takes `enabled` (default true) and
  `extra_paths`, files or directories watched in addition (`~/.config` as a
  whole is not watched; entries are absolute or start with `~/`, anything else
  is refused). A path unreadable on both sides prints as `not watched
  (unreadable)`, not as a change. Write the section only once every installed relais is
  at or above this release: older versions reject an unknown section, and
  read a `home_drift` evidence row as corrupt.

## v0.72.0

- The relais pane in Claude Code shows the programme this session runs. When
  the session holds a programme claim (or, right after `/clear`, the
  previous session left a `handoff` claim), the pane draws a window of the
  map: closed tickets as a count, the current ticket marked `◀ you` (or
  `◀ next`), what it unblocks (`○` ready, `·` blocked with `(needs …)`),
  the ready tickets in frontier order, and the counts. The status line says
  `▶ <slug> <ticket>` when no run is live. A session with no claim spends no
  row. A `/clear` in the middle of a ticket shows no programme, since
  `SessionEnd` drops `work` claims; the Handoff step's `next --claim` does.
- After a `/clear`, the pane shows "before /clear": the ended
  conversation's last messages, text only, at most 2000 characters, until
  `[ hide ]`. It survives a reload of the plugin and is replaced by the next
  `/clear`; below the pane's width the status line says it is saved.
- `relais programme session [--session <id>] [--previous <id>] [--dir
  <path>] [--json] [--no-fetch]` answers which ticket a session holds (own
  `work`, else own `handoff`, else the previous session's `handoff`) with
  the programme's tickets, standings, open blockers, dependents and ready
  order; with no claim, `{"programme": null, "reason": "none"|"expired"}`.
  It only reads. A map it cannot read is an `error` field and exit 0 with
  `--json`, and exit 1 with a `next:` line otherwise.
- The projects-root scan at session start reads every repository in time on
  a busy machine (complete reads 0/10 → 9/10 under load).
- Session-start overflow lines name every programme; programme worker
  panics stay off stderr; a gather that cannot read a repository journals
  why (`gather_error`); programme paths join by component on Windows.

## v0.71.0

- A session can claim a programme ticket. `relais programme claim <slug> <id>
  --dir <map dir>` holds it for this session (`work`), `release` lets it go,
  and `relais programme next [--from <repo>:<slug>] [--claim]` names the first
  unheld ready ticket of that programme, else of a programme no session is
  on, and with `--claim` reserves it for the next session (`handoff`). A ticket
  due later than today, or whose mode needs the person, is never chosen.
  When nothing is left, `next` parks: it prints `parked: next due <date>` (or
  `{"parked": true, "next_due": …}` with `--json`) and exits 22, a new code.
  A claim held by another live session is refused with exit 3 and the
  commands to run next.
- Claims live under the relais state directory, `claims/<repo-key>/<slug>/`,
  written under a per-programme lock, with every event in
  `claims/log.jsonl`. A `work` claim ends at its session's `SessionEnd`, when
  its ticket closes, or 8 hours after its last refresh; a `handoff` claim
  after 2 hours unless taken over. A resumed session refreshes its claims.
- The ready list at session start, `relais programme frontier` and `show`
  mark or leave out held tickets (`held by <session>`; `held_by` in JSON;
  `claimed <s8> <age>` under `frontier --all`). At a projects root the
  repository shown in full is the one with the most unheld ready tickets.
- The `programme` skill claims a ticket before working it, and recovers from
  a refused claim through `next --claim`.

## v0.70.0

- `relais hook` now also answers a `SessionStart` of source `startup` or
  `clear` whose cwd is not inside a git repository but holds repositories
  (a projects root). It reads each child main checkout that has
  `docs/programmes`, in parallel, under a 2.5 s cutoff, and prints one summary
  line per repository with ready tickets plus the full block of the
  repository whose map holds the latest `## Handoff`, naming any repository
  it could not read in time or at all. Inside a repository nothing changes. The
  journal entry gains `gather_coverage` (`read N, unread M`) for this
  gather. Programmes that exist only on origin or only in a linked worktree
  are not seen from the root.

## v0.69.0

- `relais hook` now answers a `SessionStart` of source `startup` or `clear`,
  in a git repository with programmes, with the ready tickets as session
  context: due ones first, at most 8, each programme's source locator (a
  `git show` for a ref-backed copy) and a pointer to its `## Handoff`. It
  reads with a 3 s deadline, never fetches and takes no index lock; every
  other session start stays silent. The ordering is the one `relais
  programme frontier --no-fetch` uses. The `## Handoff` heading is documented
  as relais's read contract (`relais-handoff/1`, SPEC §31).
- Every git child relais starts now sets `GIT_OPTIONAL_LOCKS=0`.
- A supervised child's exit is now polled starting at 1 ms and doubling to
  20 ms, instead of a fixed interval, so a short git call returns promptly.

## v0.68.0

- The programme skill hands off at a closed ticket. A map may carry an
  optional `## Handoff` section, replaced at each boundary. Working a ticket
  files the session's follow-ups as `task` tickets, writes the handoff in the
  closing commit, and ends with ``safe to /clear; next: `<prompt>` `` once
  nothing is in flight, which the clear-relay plugin reads.

## v0.67.0

### Changed

- **greenpiste is now greenbelay** (ADR-0071). `relais review-outcome` reads
  greenbelay's ledger (`$CLAUDE_CONFIG_DIR/greenbelay/plan-review/outcomes.jsonl`,
  schemas `greenbelay-review-*-v1`, plan root `$GREENBELAY_PLAN_ROOT`, then
  `$AMONT_AGENT_PLAN_ROOT`), and the `amont_agent` integration key (its name
  until the census) looks for the `greenbelay` binary, in `relais doctor`
  and in verification (a missing one is named in the gap). Install this
  release only once greenbelay 6.0.0 is on PATH: until then the `amont_agent`
  integration finds no binary, and runs that require it are blocked.

## v0.66.2

### Changed

- **The last follow-ups of the bounded state directory (#482).** `relais doctor` keeps a backup's file name whole after a Windows `\` separator as well as `/`; a failed run deletion's hint reads `(the next prune retries it once that error is fixed)` on both the manual `--prune-runs --write` path and the automatic prune; the doctor's width rule is documented as counting characters, so a wide (CJK) name can pass the budget (a display-width crate was considered and dropped); `PruneFailure` names the path it failed at.

## v0.66.1

### Changed

- **A failed run deletion names the `runs/.pruning-<id>` directory left on disk**, `RELAIS_AUTO_PRUNE_DAYS` is read in one place so a non-UTF-8 value is reported as invalid by both `retire --all` and `relais doctor`, and `relais doctor`'s state-directory size reads `at least` because an unreadable entry counts as 0.
- **The `--prune-runs` tally says `worktree`** for a run kept because a checkout remains beneath it, matching the per-run keep line (it said `checkout beneath`). `relais doctor`'s `purge` and `backups` lines are split and shortened so that every one fits 80 columns at the doctor's indent except the `in <state dir>` line and the `rm` lines, which carry a full path: a long statement is followed by an indented `next:` or hint line, the `backups` labels are `safe if no rollback` and `not from relais`, a long file name is cut in its middle, and an invalid prune age or an error text is cut to about 50 characters with an ellipsis.
- **The pinned-package-run keep line now reads `is pinned by a run that has not ended`.** `relais::fsutil::LockFile`, `relais::prune::human_bytes` and the shapes of `Applied::removed` and `KeepReason` changed without an alias, because relais is not published as a library and no fleet crate names them. `--prune-runs --write` and the automatic prune both add `(the next prune retries it once that error is fixed)` to a failure on a `.pruning-<id>` directory. The doctor's backup lines keep the file name of a Windows path when they are cut.

## v0.66.0

### Changed

- **`relais native contract` refuses a read hint that does not resolve at the contract's base.** A hint the base revision does not have is refused at submit: exit 2, the hint named on stderr, and nothing written to `.relais/tasks/`. It used to surface about twelve minutes later, at preflight. A contract with `from_candidate`, and one whose base does not resolve, are still checked at preflight.
- **A small scope overflow widens to 2 files and 20 lines.** `widen_scope_small_max_files` defaults to 2 (was 1) and `widen_scope_small_max_lines` to 20 (was 10). A repository that never names the keys keeps its trust grant and widens at the new limits. A repository that names them explicitly at 1 / 10 or 2 / 20 changes its authority hash and must be trusted again. ADR-0012 records the change.

## v0.65.0

### Changed

- **`relais resume --retire --all` prunes old runs.** After its retirement it deletes ended runs with a receipt untouched for 30 days, at most once a day (`runs-prune.stamp`, `runs-prune.lock`), through the same judge as `--prune-runs`; `--no-prune` skips it for one call and `RELAIS_AUTO_PRUNE_DAYS` sets the age in days (`0` turns it off). Deletion renames the run to `runs/.pruning-<id>` first, so a crash is finished by the next prune. `--prune-runs` ends with a tally of kept runs grouped by a fixed reason label (never a path or a run id). `relais resume --prune-runs --write` takes `runs-prune.lock` too: while another prune holds it, it says so on stderr, deletes nothing and exits non-zero. `--no-prune` conflicts with `--prune-runs`, and the `auto-prune off` line goes to stderr. Prune errors name their step and path, and sizes print in KiB, MiB and GiB.
- **The hook journal and `resume.log` are size-bounded.** `hook_journal.jsonl` is renamed to `hook_journal.jsonl.1` once it passes 32 MiB, and `resume.log` to `resume.log.1` once it passes 1 MiB (checked once, before `relais resume --log` opens it). One generation is kept; the live file and `.1` are mode 0600. A rotation that loses the race to another process is skipped, and a failed one is retried at the next write.

### Added

- **`relais doctor` watches the purge and lists ledger backups.** A `purge` finding warns when ended runs older than the prune age plus 3 days exist under `runs/` (the symptom, so a prune that fails every time is seen though its stamp is fresh), and prints the age of `runs-prune.stamp` (or that it is missing), the state-directory size and the effective prune age with its source; an invalid `RELAIS_AUTO_PRUNE_DAYS` is shown as invalid. It also warns when old runs wait and `runs-prune.stamp` is missing or older than 3 days, warns (naming the operation and error) when the ledger cannot be opened instead of reporting zero overdue runs, leaves live `verify/` checkouts out of the size it prints, and names the next step (`relais resume --prune-runs --write`). A `backups` note lists every `ledger*` file beside the ledger by size (at most 10 lines, then a count and total), marks `bak-v27` and `bak-v30` as safe to delete once you will not roll back with a copyable `rm`, and marks every other file as not written by relais. Neither deletes anything.

### Fixed

- **The prune requires a ledger receipt only of an `accepted` run.** relais stores a receipt for `accepted` runs alone, so the old rule kept every `blocked`, `cancelled`, `failed`, `budget_exhausted` and `accepted_by_person` run forever; those are now judged by the pin, subtree and baseline-cache checks alone, and an `accepted` run without a receipt is still kept (`no receipt in the ledger`). `relais doctor`'s `purge` finding counts the old `accepted` runs kept only for that reason, so they are no longer invisible.
- **`--prune-runs` keeps a run a pinned candidate names and a run whose subtree holds a checkout or a live, waiting or pinned package run.** A verify of a source whose run directory was pruned blocks `candidate_missing`, not `candidate_digest_mismatch`.

## v0.64.0

### Fixed

- **Merge rows that greenpiste writes after `plan-apply` are read, not dropped.** A `command` merge row carries `applied_labels` (the `role#n` findings it applied), and the merge-row reader, parsing with `deny_unknown_fields`, counted every such row invalid: 424 of 550 merge rows in this machine's ledger on 2026-11-15. They now parse; the labels themselves are not read.

## v0.63.0

### Fixed

- **Plan-review rows that greenpiste writes today are read, not dropped.** The review-outcome reader declared fewer fields than greenpiste writes (`plan.seat_source`, `plan.seat_classes`, `findings_unparsed`, and a finding's `n` without a role or disposition). Because rows are parsed with `deny_unknown_fields`, every such row was counted invalid and left out of the labels: 996 of 1,561 review rows in this machine's ledger on 2026-11-15. All 1,561 now parse. The reader also accepts greenpiste 4.3.0's `plan_id` and `plan.counts`, so that release drops nothing. With these rows admitted, an earlier review's label can move from `clean` to `unknown` (`section_changed`) when a later backend review carries a high finding parsed from its text, which has no section.

## v0.62.0

### Added

- **`relais report runs --json [--since <date>]` lists each run's start, end and hours.** One JSON document, `{"schema": 1, "since": …, "runs": […]}`, with one object per root run created in the window: `id`, `repo`, `root_session`, `status`, `started_at` (the first attempt's start), `ended_at` (`null` while the run goes on) and `hours` (a run still going is counted to now). It is for another tool to join on: greenpiste's time-to-done measure matches `root_session` against a plan's sessions. It only reads: it opens the ledger read-only, imports no usage and runs none of `report`'s other sections, and a machine with no ledger gets an empty list. `--json` is required, and `report`'s own flags (`--by`, `--no-import`, `--since` before `runs`) are refused with it. The default window starts on the first of the current month, UTC, as `report` does. `--since` takes a date (`2026-11-08`) or an RFC3339 time, and anything else exits 2, never a silently wrong window; a terminal run whose last attempt never recorded its end ends at the run's last update; a reader closing the pipe early is not an error.

## v0.61.0

- **Plan-review outcomes are read under greenpiste's new data names.** The ledger is read from `<config>/greenpiste/plan-review/outcomes.jsonl`, and from `<config>/amont-agent/plan-review/outcomes.jsonl` only while the new file is absent. Rows with schema `greenpiste-review-outcome-v1` or `amont-agent-review-outcome-v1` are read, as are merge rows `greenpiste-review-merge-v1` or `amont-agent-review-merge-v1`. The plan root comes from `GREENPISTE_PLAN_ROOT`, then `AMONT_AGENT_PLAN_ROOT`. The quiet watcher already skips both writers' temp files (any dotfile). The old names go at the programme census.

## v0.60.0

- **A task's gate check is named `greengate-gate@<tree7>` (ADR-0068).** The plugin names the check for the greengate stamp it reads, where it named `amont-gate@<tree7>` before. Ledger rows written earlier keep `amont-gate@`; the name is stored as written and `kind = gate` alone marks a gate check, so a count of gate checks counts by `kind`, not by name, and nothing in the ledger is rewritten. The gate stamp reader is unchanged: it reads `refs/notes/greengate-gate` and, until the census that closes the 30-day window, `refs/notes/amont-gate`.

## v0.59.0

### Added

- **A `task` programme ticket may carry `due = "YYYY-MM-DD"`.** `relais programme check` accepts it there and refuses it malformed or on another ticket type. `relais programme frontier` lists due tickets first, soonest first, then the undated ones in id order, prefixes the name with `[due YYYY-MM-DD] ` or `[overdue YYYY-MM-DD] `, and adds `due` and `overdue` (both `null` when unset) to `--json`. An older relais refuses the key, so no programme should carry `due` until this release is installed. A problem on an indented or quoted front-matter key (`  status = …`, `"status" = …`) now names that key's own line, not line 2.

## v0.58.0

- **relais reads the gate stamp greengate writes under its green name (ADR-0068).** `relais native gate-stamp` reads `refs/notes/greengate-gate` first and `refs/notes/amont-gate` only when the green ref has no note for the tree, so a task's `amont-gate@<tree7>` check counts a push stamped by greengate before and after its notes switch. A note must carry its ref's header (`greengate-gate-v1` or `amont-gate-v1`); a note under one ref with the other's header reads as unstamped, and the other ref is not tried. The old ref is read until the census that closes the 30-day window.

## v0.57.0

- **relais sizes the host queue from the same cores and keys as greengate (greengate ADR-0021).** A command queued on the host slots now runs `weight × cores / slots cap` jobs wide, counting the physical cores the slots count, so a weight means the same width whoever holds it. On a 6-core, 12-thread laptop that is 2 wide where relais ran 4 (its logical count over its own coordinator cap); with no host queue (`shared_host_slots = "off"`, or `greengate.hostSlots 0`) the coordinator's cap shares the cores as before. relais reads `GREENGATE_HOST_SLOTS` / `GREENGATE_HOST_CORES` and `greengate.hostSlots` / `greengate.hostCores` through the slots crate, so nothing needs copying by hand: `[resources] host_slots` is deprecated (it still wins; `relais doctor` says so and names a mismatch), and `greengate.hostSlots 0` leaves the host slots off for relais too. The coordinator's own default cap is unchanged, a quarter of the logical cores. A command queued nowhere (slots off, or a slot directory refused) keeps the coordinator's share. `GREENGATE_HOST_SLOTS` outranks `host_slots`, and `host_slots = 0` turns the host slots off; whichever setting turns them off, the run's note and the doctor name it and how to undo it. Wait lines in `waits.jsonl` carry the width (`jobs`), `cap` and `cores`. `relais doctor` prints in words how many jobs a weight-1 command runs, says which `host_slots` value applies and which setting turned the slots off, warns of a host key it could not read or a `--global` config git could not read, and warns of an `amont.hostSlots` / `amont.hostCores` that greengate 4.0 no longer reads (`greengate migrate --global`). Uses `greenharness-slots` 4.0.0, the version already linked.

## v0.56.0

- **relais joins the host queue greengate 4.0 owns, under its new names.** It links the `greenharness-slots` crate instead of `amont-slots`, so the queue directory is `greenharness-slots` (`GREENHARNESS_SLOT_DIR` names another), a holder's marker is `GREENHARNESS_HOST_SLOT=held`, and the sizing keys are `greengate.hostSlots` / `greengate.hostCores`. A lock directory cannot be read under two names, so install this with greengate 4.0 and greenpiste, with no host slot held: apart, the host runs two queues. An `AMONT_HOST_SLOT` in a check's environment is no longer read, so no check of an old binary may be running while you install. relais's own checks set greengate 4.0's `GREENGATE_ON_BUSY=wait` in place of `AMONT_ON_BUSY`, which 4.0 does not read.

## v0.55.0

- **A repair gets a guaranteed wall time (ADR-0014).** A repair or an escalation no longer starts with only what the earlier attempts left of the work budget: it gets at least `[execution] min_repair_seconds` (default 600) or `min_escalation_seconds` (default 900), capped at the effective `max_wall_seconds`. The work budget is extended by the shortfall, paid from the run's total, and `relais explain` shows it on the `worker_dispatched` line (`work_extended_s`). When the total cannot cover the floor, the attempt is not launched and the run ends `budget_exhausted` with `cause: repair_floor_exceeds_total`, naming the key and `limits.total_seconds`. Set a key to `0` for the old behaviour. A policy that names neither key keeps its authority hash, so no trust grant needs renewing. A worker that waits in the admission queue is now launched with no more than the run's total has left; reviewers keep their 300 s floor.

## v0.54.0

- **relais reads greengate 4.0's names beside the old ones.** A repository's gates come from `greengate.conf` when it has one, else `amont.conf`, and are labelled with the file they came from (`greengate.conf: pre-commit cargo-test`). A `greengate-list-v1` answer from `list --json` is read like `amont-list-v1`, in policy detection and in verification's inventory; a refusal now names both formats. `greengate.conf` is protected repository configuration, as `amont.conf` is. Nothing changes in a repository that still has only `amont.conf`.
- **A `kind: verify` contract relais cannot write is now recorded, not dropped.** The run's message says why the verify command is missing.

## v0.53.0

- **A worker that hits its wall time no longer loses its work (ADR-0012).** relais now confirms the worker stopped, keeps the tree it left as the attempt's candidate, and answers the run itself with a `kind: verify` successor that checks and reviews it. The run ends `cancelled (timed_out_verify_queued)` and exits 7, not 6 (interrupted): a script that branched on 6 for a wall-time end should also handle 7 with that code. `[execution] verify_timed_out = false` restores the old stop.
- **A small edit just outside the scope is widened like a test (ADR-0012).** A scope overflow of test paths plus one non-test file of 10 or fewer changed lines is answered by relais with a verify successor (`cancelled (scope_widened_small)`). Tune it with `[execution] widen_scope_small_max_files` and `widen_scope_small_max_lines`; `widen_scope_small_max_files = 0` turns it off.
- **Every successor relais writes for itself is reviewed.** Its review is raised to at least `required`, so a source-only change from a review-off contract is still read, and a successor of such a settle is never settled again.
- **`relais report` counts these settles (`auto_settled`, report schema 18).** It shows each rule and how its successors ended, so the effect can be measured.
- **`status` and the outcome message cost the session fewer tokens.** The `status` tool with a run id returns each phase as one line and `elapsed_s` instead of milliseconds. `output: true` returns the failing lines of a check before its tail, so a failure above the last 40 lines is no longer missed. The outcome message of a run that stopped without a reason of its own quotes the runner's last two stderr lines, and the relais skill now says to wait for the outcome instead of polling `status`. The shape of the `status` reply with a run id changed, so reinstall the plugin after upgrading.
- **`relais programme list|frontier|show|check` read origin, fetched, unless a checkout holds local work on the programme.** Each command first runs `git fetch --prune origin` (bounded to about 10 s, `list` up to 8 repositories at once; a failure is one stderr line and the last fetch is read; `--no-fetch` skips it). Only repositories that can hold a programme are fetched and read. A programme is then read from a checkout's files when that checkout has local work on it (uncommitted changes, or a HEAD whose tree for the programme origin never held, so a squash-merged branch is not local work) that is no older than origin's last change to it, so a forgotten branch never hides newer closures, and otherwise from `origin`'s default branch (`origin/HEAD`, else `origin/main`) through git, so a programme charted, or a ticket closed, upstream shows before the checkout pulls it. `list` also looks in linked worktrees, so a programme charted on an unpushed branch is listed, and names each programme once, from the newest copy with local work. `frontier <dir>` accepts a programme only origin holds, absent on disk. Text `list` rows gain a fourth tab-separated column, the source (the ref, such as `origin/main`, or `working-tree`): a `read path dest counts` loop now gets it at the end of `counts`. `--json` rows of `list`, and `check --json`, gain `source`. A `check` problem read from origin reads `<path>:<line>: (origin/main) <message>`.
- **relais reviews only on request (ADR-0013).** The semantic reviewer runs only when the routed level is `review: required` (from the contract, a `[[risk]]` floor or a risk hint). A candidate that edits tests is no longer reviewed for that alone: the edited paths stay on the receipt, and `relais run` and `relais report` print `tests edited; not reviewed (review: optional)`. An `inspect` run below `required` dispatches no report review; its report criteria are met by the report existing, recorded as `settled_via: report_exists` and counted as not independent, and an empty report still fails. Receipts gain `review_level`, and `relais report --json` runs gain `verification_inputs_changed`, `reviewed` and `review_level` (report `schema_version` 18). Add `"review": "required"` to a contract that should still be reviewed. **Upgrade requirement:** receipts written by this version carry `settled_via = report_exists`; relais older than this version refuses them — upgrade every relais (plugin and coordinator) together.
- **relais checks the base only after a red candidate (ADR-0013).** A base neither cached nor proven by amont is deferred: the worker starts at once, the run prints `baseline · deferred · checked if a check fails`, and receipts gain `baseline_deferred` (old receipts read `false`). When a candidate fails checks, relais runs the base's setup once and only those checks on it (`baseline · on demand · N checks`), logged under their profile index (`base-cmd{index}`); a later red attempt reuses what it found. A green run never runs the base. That base run draws on the total budget only and is taken out of the work budget. Its endings (`baseline_unrunnable`, `baseline_resource_exhausted`, `verification_setup_failed` at the base, a lease stop, a cancel) now come after a paid worker, so the attempt keeps its candidate and the message ends with the command that verifies it again, `relais run --task <run>/verify-candidate-<n>.json` (a `kind: verify` contract relais writes beside the run). A `kind: verify` change never runs the base: a red check fails it outright. `relais run` prints `tests edited; not reviewed (…)` on stderr. The baseline cache is read-only: entries an older relais wrote still serve, and no run writes new ones.

## v0.52.1

- The same code as v0.52.0, whose release run was created without its macOS, aarch64 Linux, guard and publish jobs and could not be retried, so v0.52.0 was never published.

## v0.52.0

- **Prompts give a code rule in full only when a reviewer judges it (ADR-0066).** A rule its `**Checked by:**` line leaves to a tool (the adr-lint candidate pass, a compiler, a formatter, a lint) is one line in the worker's prompt, and in the reviewer's unless a candidate of the patch names it; a rule with a judge part, or no readable line, stays in full. The reviewer gets the process rules as one line each instead of their statements, and the reviewer agents gain `mcp__aval__aval_rule` to read one in full. Each run journals the rule ids it gave as lines, as a `guidance_index` decision event in its `events.jsonl` (a new `what`: readers that list decisions see one more kind). Measured over two weeks: reviewer prompts 72 KB, worker prompts 68 KB; expected about 55 KB and 60 KB.

## v0.51.0

- **The bundled SQLite moves past RUSTSEC-2026-0459.** `rusqlite` is now 0.41 (libsqlite3-sys 0.39), and the minimum supported Rust version becomes 1.89.
- **A native worker that loops can be stopped (`[execution] loop_threshold`).** A worker that repeated one failing Bash command with no edit between kept running until `max_wall_seconds`, and the ladder never moved. relais now reads the worker's transcript while it runs. With `loop_threshold = N` (minimum 2), the Nth identical failure stops the agent, waits for the stop to be acknowledged (fencing the tree if it is not), and runs the next rung: a repair at higher effort, then the escalation model, with the looped command and its error line in the next prompt. A looping run that runs out of attempts ends `failed (worker_looped)`, exit code 4 where it used to end `interrupted` at the wall clock. The key is unset by default, and the detector then runs in shadow at N=3: it prints `relais: shadow: would stop attempt <n>: …` and stops nothing. A contract may raise the threshold or turn the guard off with `limits.loop_threshold = 0`. An older relais calls a stored `worker_looped` reason corrupt when it salvages the run, so roll back by unsetting the key, not by installing an older binary.

## v0.50.3

- **A worker relais gives up on is told to stop, even before it is bound (#408).** When a session's plugin stopped saying hello, relais ended the attempt `mod_gone` but left its agent running, and that agent went on editing the in-place worktree. relais now sends the plugin a stop for the dispatch, as it already did on a cancel or a timeout. When it never saw the agent bound (the `bound` call is what failed), the stop names only the dispatch, and the plugin stops the agent it spawned for it. A repair names the agent it continues from the start, so a stopped one is never continued. Timeouts and cancels before an agent was bound now send that stop too.

## v0.50.2

- **Removing the session's working directory no longer loses a run (#408).** The plugin started every `relais native` call in the session's working directory. Once that directory was removed (a worktree torn down while a run was live), each spawn failed with ENOENT before relais ran. The hello stopped, and relais marked the in-place worker lost while it kept writing. Calls that name a session or run and read no repository (hello, status, cancel, the dispatch callbacks) now run from HOME. Calls that need the repository (router state, router observations, `relais learn`) keep its directory and run again from HOME only when it is gone.

## v0.50.1

- **A failed stamped check is repaired, not reported as a gap (#397).** When a profile command `amont run --stamp <gate>` failed (unformatted code, a clippy warning, a failing test), relais still asked amont for the gate's verdict, found none recorded, and stopped the run `needs_decision (verification_gap)` before the repair the failure called for. relais now asks amont only about gates whose command passed: a failed one goes to repair like any failing check, and a passing gate whose verdict amont did not record is still a gap.

## v0.50.0

- **A misshapen acceptance entry says what is wrong.** A contract whose acceptance entry was neither a string nor a valid declared criterion was refused with "data did not match any variant of untagged enum AcceptanceEntry", which named nothing. That message was most of the ~9% of runs refused in the last two weeks. The refusal now names the entry (`acceptance[1]`), the fault (``unknown field `criterion` ``, ``unknown variant `report` ``, ``missing field `evidence` ``) and the shape that parses, with every evidence kind. Valid JSON with the wrong shape now reads "contract does not match the schema", not "contract is not valid JSON", which is kept for real syntax errors. An unknown field nested inside the contract (an entry, `limits`, `candidate`) keeps its full message instead of being reported as an unknown field of the contract itself. The `/relais` skill now shows a declared criterion in full: the field is `statement`.
- **The worker gets the reviewer's code rules, also in a repository with no corpus (#351).** Preflight resolves one guidance snapshot, and the worker's code-rules block and the reviewer's are both rendered from it, so they carry the same complete rule texts. When the repository has no decisions corpus of its own (`aval rules` exits 3), the code rules are read from the decisions pack embedded in relais (written once under the state directory, keyed by its hash), so a default install gets them with nothing configured; `RELAIS_FLEET_DECISIONS` names a directory to use instead; a gap is recorded only when neither has them. adr-lint's candidates are still asked for after the candidate exists, and refer to rules whose text the worker already had; the reviewer still blocks on a violation. The snapshot is 55 active code rules, 48,918 bytes (about 12,200 tokens) for relais, and a repository with no corpus on a default install gets the same 55 rules and size from the embedded pack.
- **A successor is reviewed on its own changes (#352).** A `from_candidate` run now has its reviewer read only the patch from the inherited tree when the ledger holds a review of the source run that found nothing in exactly that tree under the current rules. Otherwise (no review, findings, an unavailable review, other rules, or a merge that changed the inherited tree) it reviews the full patch against the base, so an unreviewed inherited violation still reaches a reviewer. Either way the review brief lists the files the predecessor changed as inherited, and the verified and kept patch is unchanged.
- **A typed answer must name something runnable (#347).** `relais init --detect --command` refuses a bare acknowledgement (yes, y, ok, okay, no, n, any case) with its own message, then a program that is not a file in the repository, not `node_modules/.bin/<name>` and not on the local `PATH` (the message says the check is local). The plugin shows that refusal in the second question and in its decline, and the already-allowed answers list the commands changed since the grant, once: the plugin then calls the new `relais trust show --json --mark-reported`, which records the change as reported so the next `trust show` no longer returns it.
- **Test processes no longer replace each other's warmed fake executable (#377).** The integration tests' shared fake is now published by hard link, so a second process that finds it already there keeps the first process's inode instead of renaming a cold copy over it.
- **A setup queue that runs out ends blocked, and abandoning an untouched run frees its worktree (#382).** A lease stop while the task worktree's setup queued for a host slot now ends the run `blocked (admission_wait_exhausted)`, exit 3, as the baseline's does, instead of `interrupted`. `relais decide abandon` of an interrupted in-place run whose `HEAD` did not move and whose working tree equals its start snapshot now retires the worktree marker; with edits the marker stays and the answer still names `relais resume --retire <run>`.
- **An in-place run whose worker was lost keeps its tree fenced until the worker is proved stopped (#369).** When the relais plugin of the session goes silent mid-attempt (`mod_gone`), nothing has stopped the worker and it may still be writing your worktree. The attempt now keeps no candidate and is not verified, and the in-place marker records an `orphan` (dispatch, session, agent id or none, `since`, and `escalate_at` two hours later). The runner reports it to the coordinator (wire protocol 7), which journals it beside the ledger across restarts and writes a `stopped` confirmation into the marker when the plugin's `SubagentStop` names that agent, whether the dispatch is still bound or already settled, or at once when the stop was already seen. The agent id on the marker is the runner's or, when the runner reported none, the one the coordinator's own record of the dispatch names: `report_orphan` writes that agent into the marker's `orphan` too, so the refusal text names the agent whose stop frees the tree, and the coordinator drops a held orphan from its table and journal once the marker is confirmed. An orphan that neither side can name an agent for is freed only by `relais resume --retire <run> --worker-stopped`, your word after closing that Claude Code session, which is recorded on the run. Elapsed time never frees it: past `escalate_at`, `relais status` and the refusals say a stop confirmation or `--worker-stopped` is still required. While it stands, `relais resume --retire`, `relais decide abandon` and a new in-place run in that worktree are refused `inplace_worker_may_run`, naming the dispatch, its age and what frees it. Rolling back to v0.48 ignores the `orphan` field, so its `resume --retire` would retire the fenced tree.

## v0.49.0

- **`relais report` shows what each harness step costs beside what it caught.** Every `harness.steps[].models[]` row gains `cost_micros`, `tokens`, `cost_completeness`, `cost_per_caught_micros` and `tokens_per_caught`; the last two are `null` when nothing was caught. The text report puts the cost on its own line under each row, `cost: $X.XX total, $Y.YY/catch` (`<$0.01` for a known cost under half a cent), with `(est.)` after the total when the cost is priced from tokens, `(lower bound)` when some usage was cut short and `(partial)` when some dispatch or attempt reported no cost. A step whose usage rows reported no cost at all shows `cost_micros: null` and a `cost unknown` line, never `$0.00`. A model that ran only an earlier dispatch of a run appears with `ran`, `caught` and `no_verdict` all 0, carrying its cost alone, and the text says `earlier dispatches only`. The report schema goes from 16 to 17.

## v0.48.2

- **A check can no longer be stopped by the terminal.** Setup steps and checks now start with stdin at end of file and, on unix, in their own session with no controlling terminal. A check that asked a question on `/dev/tty` (amont's install journey did) used to be stopped by SIGTTIN and sit there until its timeout when relais ran from a terminal; it now gets an error at once and the check ends on its own. A check that needs an answer must take it from its arguments or environment.

## v0.48.1

- **Escalation and review default to Opus, not Fable.** `relais init` writes `[models.escalation] id = "opus"`, and the `relais-review` advisory agent that `relais install` writes runs on `opus`. Fable cost too much for the escalation rung, which also reviews every Sonnet-written candidate. An existing `relais.toml` keeps its own model; edit its `[models.escalation]` to switch.
- Also in this release: the session routing rule applies only to Claude sessions (#390), and a cancelled run reports its artifacts accurately (#391).

## v0.48.0

- **A holdout store declares its own holdouts.** At preflight relais reads `<repo>/<name>/holdout.toml` and `check.sh` from the store `[holdouts] store` names, at one commit per run, through a shared cache of shallow fetches. A machine.toml table of the same name still wins, and `{ enabled = false }` turns a store holdout off. A `holdout.toml` that does not parse refuses the run (`holdout_declaration_invalid`). An unreachable store refuses a named holdout as `holdout_unreadable` and records `holdout_store_unreachable`.
- **A store holdout runs only at a fingerprint the person confirmed.** The fingerprint covers the whole effective declaration and the files it supplies. Any change asks again, and a symlink anywhere in a holdout is refused without being read. `relais trust holdouts` shows each new or changed holdout's declaration and diffs, and `--accept <name> --sha <sha> --fingerprint <fp>` confirms exactly that version; a store that moved meanwhile is refused as stale. Confirmations live in the new ledger table `holdout_confirmations`, and the ledger migrates to v48. Until a holdout is confirmed, it is skipped when attached and refuses the run when named (`holdout_unconfirmed`).
- **The plugin asks.** `mcp__relais__trust_holdouts` puts each review in Claude Code's dialog. A review too long to show whole is confirmed in a terminal instead. The model is refused a `relais trust holdouts --accept` in Bash.
- **You can see them.** `relais doctor` lists each holdout with its source (store or machine) and confirmation state. `relais plan` marks an attached holdout that is not confirmed. `relais report` counts unconfirmed skips separately.
- The holdout definition digest now covers the declaration's source, timeout, inputs and attach rule. Definitions frozen before this release still compare under the old formula, so the upgrade reports no spurious changes.

## v0.47.0

- **A run the queue ends names the candidate it keeps.** When `admission_wait` runs out while a candidate is verified, the run still ends `blocked (admission_wait_exhausted)`, and the outcome now says how to verify the candidate again without a worker: a `kind: verify` run naming `candidate {run, index}`. Its transition detail carries `candidate {run, index, sha}`; a `kind: verify` run names its source run. The attempt row is closed `blocked` with its sha, where it used to stay `verifying`. A reviewer whose admission runs out ends `needs_review` (review unavailable) with the same recovery in its text. The text no longer says "nothing was launched" when a worker already made the candidate.
- **The release signs its attestations.** CI signs the gate attestations on each push to main, and the release requires them signed.

## v0.46.0

- **Each check records when it queued, started and ended.** Every check outcome and retry, setup steps included, carries `timing` (queued, admitted, started and ended instants, slot wait and run time), stored in a new `check_timings` ledger table. `relais report` prints per-check p50/p90 run and slot-wait times, with reused baseline outcomes apart. The ledger migrates to v47.
- **A profile can run its gates through amont, and the push then skips them.** A profile command `amont run --stamp <gate>` (amont 1.66) runs an amont gate and records its verdict on the candidate's tree. After the profile, relais asks `amont stamps --json`: a gate reported `deferred` or `absent`, or no answer (amont missing or older than 1.66), is a verification gap, never a pass. relais's own profile now runs `cargo-fmt`, `clippy`, `module-cycles`, the two child-cycle gates, `cargo-test` and `plugin-test` this way, and `amont.conf` is a verification input.
- **A base amont already proved is not run again.** When every profile gate is `stamped` or `attested` on the base tree on this platform, and the toolchain is identified, the baseline run is skipped and the receipt says `baseline_proven: true`. A proof writes nothing to the baseline cache.
- **`relais resume --prune-runs [<days>]`** (30 days by default) lists the run directories under `runs/` untouched for that long, each with its verdict and the evidence rows deleting it would leave dangling. A preview deletes nothing. `--write` deletes only runs that have ended, wait on nobody, have their receipt in the ledger and are not cited by a baseline-cache entry; it also removes the empty verify directories of ended runs.
- **An ended run no longer leaves an empty `verify/<run>/` directory behind.** The run removes it at its end, and the next run start or `relais resume --retire` removes those earlier runs left (74 had piled up since September). A directory that still holds a file is kept.

## v0.45.0

- `relais programme list` names each map once: it scans primary checkouts only, so a linked worktree of a repository no longer repeats its maps.
- `relais programme frontier --all` and `show` give each in-flight ticket its branch's last-commit age (`5m`, `3h`, `2d`), and their `--json` in-flight entries carry `branch_age_secs`. The `programme` skill now says where the `prog/` branch lives and how to give a ticket up.

## v0.44.0

### Fixed

- **`relais --bogus --help` prints the help and exits 0**: help wins over an
  unknown argument (cli.help.help-and-version), at the top level and after a
  subcommand, which gets its own help. An unknown argument alone is still a
  usage error with exit 2, and `--help` after `--` is not a request for help.
- A check that ends on its own time limit now runs once more (only that check, not the suite, and with no worker) before it is judged (baseline, candidate and holdout checks, not setup steps, and not a check a run budget cut): a pass on that run is marked `flaky` with the reason `timed_out_then_passed` (new `reason` on the `flaky` event), so a contended machine no longer buys a repair or blocks a base; a check that times out twice fails as before (SPEC §9, §29).

## v0.43.0

- `relais programme list|frontier|show|check` read a programme map (`docs/programmes/<slug>/map.md` and one TOML-frontmatter ticket file per decision, ADR-0051) and answer which decision tickets are ready: open, every blocker closed, and no `prog/<slug>/<id>` branch (local or `origin`) working them. `check` reports every problem as `path:line: message` on stderr and exits 2 when there is one. All four are read-only and open no ledger, coordinator or machine config (SPEC §31).

## v0.42.0

- `relais dataset seed <file|-> [--json]` writes a described set of runs into a new ledger, so `relais report` can be checked against known counts (used by the value-checking holdout). The runs are JSON lines, with an optional first line `{"seed_schema": 1}`. Each line gives a status, `accepted_by`, `created_at`, `cost_micros`, holdouts and exposures, and they go through the same ledger writers as real runs.
  - It refuses (exit 2) unless `RELAIS_STATE_DIR` names a directory other than the default one, however spelled, with no `ledger.sqlite`, `-wal` or `-shm` in it.
  - A bad file is refused whole, each bad line printed as `file:line: reason`.
  - I/O errors exit 1. With `--json`, stdout carries only `{seeded, ledger}`.
  - The ledger appears complete or not at all: it is staged per invocation and published with `hard_link`.

## v0.41.0

- A holdout can attach to runs without the contract naming it (ADR-0045 widening). Give its machine.toml declaration `attach = { task_types = [...], paths = [...] }`. A `change` or `verify` run whose routing type is listed and whose write scope could touch one of the paths then gets a mandatory `attached:<name>` criterion, unless a mandatory contract criterion already names the holdout. `unclassified` is refused, and an error names the key path. The attached criterion is rebuilt from the ledger after preflight and inherited by successors. No model sees it in a first prompt; a retry shows only its statement, verdict and failing tests, and `relais decide` adds where it was declared.
- An attached holdout whose store cannot be read (unreachable, missing, or a ref that does not resolve) is skipped, with a `holdout_attach_skipped` event and a skipped row that is never a catch. A named holdout still refuses the run.
- A run's holdouts run concurrently, each in its own copy and `CARGO_TARGET_DIR`. The receipt records `wall_ms` and `source` (`named` or `attached`) for each holdout.
- Ledger schema 46 adds `source` to `holdout_definitions` and `holdout_outcomes`; existing rows read as `named`. `relais report --json` schema 16 adds `holdouts.by_source` (`named` and `attached` runs and catches, and attached `skipped`), with a by-source line in the text view.
- `relais plan` lists the holdouts that would attach (`holdout <name> attached: task type <t>, path <glob>`), and those it would skip, also under `holdouts.attached` and `holdouts.skipped` in `--json`.

## v0.40.0

- A routed task that edited no file, launched nothing that could write one (a Bash writer such as `sed -i`, a subagent the router did not create, a relais run or replay) and was not aborted now ends `answered` instead of `unknown` (answered-outcome plan, relais#333). `answered` is reported on its own line, `answered (no file edited, never a label): N`, broken down by task kind, and it is never a completed task, a strong outcome or a learning label. The outcomes line keeps its shape, so `unknown rate` now counts only tasks that edited, or could have edited, something without a recognised check: on one live ledger it went from 50% to 19%.
- A subagent task records its parent task (`parent_task_id`, with `parent_link_recorded` on every new record), and the report buckets unknown subagents by their parent's outcome (`subagent unknown by parent:`). Rows recorded before this release count on their own line, `parent link not captured: N`.
- A Bash command that runs a build or test runner but matches no check records the prefix you would paste into `checks`, such as `make check` or `npm run test`, and nothing more (no path, value or later argument; at most 5 per task, prefixed with the repository's name). The report lists the top five under `unmatched check commands`; relais refuses any other shape.
- `relais native router-state` serves `accepts`: `answered`, `parent_task_id`, `unmatched_checks`. The plugin sends the new form only when all three are listed, so a plugin talking to an older relais sends `unknown` and none of the new fields, whatever the version numbers.
- Ledger schema 45 (expand-only): it adds three `router_tasks` columns and backfills `answered` onto ended `unknown` question and review rows with no files and no `aborted` signal, marked `outcome_source = 'backfill_v45'`. Undo with `UPDATE router_tasks SET outcome = 'unknown', outcome_source = 'own', completed_at_end = CASE WHEN completed_at_end = 'answered' THEN 'unknown' ELSE completed_at_end END WHERE outcome_source = 'backfill_v45'`. `relais report --json` is at schema 15 (`answered` under `session_routing`).
- Before upgrading, stop the coordinator and back the ledger up (`sqlite3 <state>/ledger.sqlite ".backup <file>"`): v0.39 and older refuse a schema 45 ledger. Install the binary, then reinstall the plugin.

## v0.39.0

- `relais doctor --json` carries an `integration` object (`state`, `plugin_version`, `binary`, and `reason` when the state is `unknown`), documented in docs/INTEGRATIONS.md. It is derived from the same single `claude plugin list --json` reading as the `plugin` finding, so the two agree, including for a plugin installed at project scope only.
- The Claude Code install no longer writes the `relais-verified-push` and `relais-architecture-conflict` skills, and removes the unmodified copies it wrote earlier. Published skills come from the `greenharness/skills` repository, placed by `grh` (ADR-0050); relais keeps its plugin, the `/relais` skill and its three agents.

## v0.38.0

- relais joins amont's one host queue by default (amont ADR-0014, relais#343). Its checks take host slots through amont's `amont-slots` crate instead of relais's own copy of the flock protocol, in amont's slot directory, with no `machine.toml` needed. Every heavy job on the machine, amont's git-hook gates, relais's checks and anything run through `amont slot run`, then waits in one ordered queue. `[resources] shared_host_slots = "off"` keeps the coordinator's queue alone. The queue sizes itself from the machine, unless `[resources] host_slots = N` fixes it; set that to match `git config amont.hostSlots` when you set one.
- The runner holds a check's host slots, never the check: a daemon a check leaves behind no longer keeps a slot.
- A wait for a host slot says whom it waits behind. `waiting_for_slot` carries `behind`, and the pane reads "waiting for a host slot behind relais: cargo test (amont-wt-x, 4m)".

## v0.37.0

- A holdout command killed by its timeout now settles as its own outcome, `timed_out` (relais#324). It used to read as `did_not_build`, or as `failed` when it had written a report, and a `failed` holdout on green checks counts as a holdout catch, so machine load could produce a false catch. A timed-out holdout is never a catch; its gap says ``holdout `<name>` timed out after its time limit; raise the holdout's `timeout_seconds` ``, and its kept log ends `holdout timed out after <n> s`. SPEC §10 documents the 300 s default and suggests declaring a timeout for a holdout that builds.
- A base check cut off by a spent run budget ends the run on that budget, `budget_exhausted` naming the total, instead of `blocked (baseline_unrunnable)` quoting the check's own limit (relais#329). A base check's timeout is clipped to what is left of the total, so with a short total on a slow machine the budget, not the check, ended it. A check cut off by its own `timeout_seconds` with budget left is still `baseline_unrunnable`.

## v0.36.0

- relais runs without aval installed (decisions ADR-0047). When aval is confirmed absent (no `bin` declared under `[integrations]`, and no `PATH` entry named `aval` in any form) and `[integrations] aval` is optional or unset, the decision keys a contract names or a mapping matches are not resolved: they are one guidance gap, `aval: not installed, decision keys <k> not checked (reported, not passed)`, and the run goes on. Before, the run ended in preflight with `AvalToolFailure`. An installed aval that fails, a non-executable or dangling `aval`, a bad shebang or a declared `bin` that is missing still block, and `required` and `off` behave as before. The declared `bin` is now the program resolved, as the probe already used.
- `relais init` proposes every integration `optional`, under two comment lines that name what each mode does; it used to propose `required` for aval and amont when the repository used them. A run blocked on a missing `required` integration names the edit: `set [integrations] <name> = "optional" in relais.toml to run without it`. Existing `relais.toml` files are not changed.

## v0.35.2

- The coordinator measures the disk at most once a second per path (relais#284). Polling a queue held back by the disk floor used to probe every queued request's paths on every poll, under the admission lock; a measurement is now reused for one second, so the cost of a poll no longer grows with the queue. A raised `available` is seen within a second.

## v0.35.1

- Scoped decisions reach the agents (decisions ADR-0046, aval 1.11.0). A repository that declares `in_scopes` gets its stack decisions from aval by default; the reviewer's decisions block now names the scope that answered (`key (record, scope): choice`), and worker lines do too. A cross-scope contradiction keeps its head ADR ids and the scopes that disagree, so the blocked message names each scope and ADR instead of a count.
- The worker's ranked decisions are trimmed whole entries at a time when they pass the 16 KiB guidance budget, rules before keys, named in a `relevant partial` gap. Before, the whole block was dropped once it passed the budget, which `aval relevant --top 20` made common, so a worker could get no decisions at all.

## v0.35.0

- Holdouts are counted (ADR-0045, phase 4). Each holdout a verification runs is recorded with whether the profile's checks were green on that candidate, and when a run ends relais scans the transcript of each of its agent dispatches for tool calls that named a holdout location (the store, the holdouts state directory, machine.toml, an overlay path, a config path), storing the marker's name only. A transcript that cannot be read is no exposure and is a run event, `holdout_exposure_unread`. `relais report` and `relais report --json` (schema 14) gain `holdouts`: `holdout_runs`, `holdout_catches` (runs where a holdout failed while the profile checks passed) and `holdout_exposures` (runs where a worker named a holdout location, with a count per marker). The ledger moves to schema v44 (the `holdout_outcomes` and `holdout_exposures` tables, expand-only); a relais from before schema 44 cannot read the upgraded ledger, so before upgrading stop the coordinator and copy the ledger with `sqlite3 <state>/ledger.sqlite ".backup <file>"`.

## v0.34.0

- Seeding a verification or holdout tree from the run's own tree no longer waits 30 s for its dependency directories to look still (relais#304). The run's writers have ended by then, and a timestamp could not tell a busy build from a finished one anyway: a `cargo build` left `target/` looking still for 30.1 s while it was still running. These seeds now record `workspace_seed_unwaited`. Seeds from your own workspace keep the 30 s wait. A failed verification setup now records a `verification_setup_gap` decision. The trust is best-effort: a native worker's background child, or you writing in an in-place tree, is not seen, and the rollback is a release that restores the wait.
- A contract criterion can name a holdout as its evidence (ADR-0045, phase 2): `{"kind": "holdout", "name": "..."}`, declared in machine.toml `[holdouts]`. `relais run` and `relais plan` resolve it before any worker runs and refuse it with `holdout_unknown`, `holdout_no_junit`, `holdout_bad_overlay`, `holdout_overlay_exists` or `holdout_unreadable`; the context manifest records each holdout's name, commit and digest.
- A holdout now runs at verification (ADR-0045, phase 3a). relais fetches the store at the recorded commit outside every worktree, runs the holdout command in a second verification copy made after the profile's checks, and settles the criterion from the exit status and the JUnit report: a failed or skipped test, or a missing report, leaves it unmet, and the gap names the criterion, the holdout and the failing test ids only. The receipt gains `holdouts`. A store that cannot be fetched ends the run `blocked (holdout_unfetchable)` with the candidate kept. The store is fetched once per run, each fetch step is bounded by the smaller of 60 s and what is left of the run's budgets, and the run's holdout directory is removed at its terminal state; run start and `relais resume --retire` sweep the directories of ended runs.
- A holdout can no longer be reached or bent by a worker (ADR-0045, phase 3b). A candidate that writes a holdout's overlay path ends the run `failed (holdout_overlay_collision)` with no repair. A declaration's new optional `inputs` globs are protected verification inputs, so changing one stops the run `needs_decision`. A failed holdout is now repaired like a red check, with only the criterion and the failing test ids in the repair, escalation and reviewer prompts; when the attempts run out on holdout gaps alone the run ends `needs_decision (holdout_failed)` with a detail naming the holdout, its commit, the failing tests and the kept log. A missing repository name gets its own `holdout_unknown` detail.
- A successor is judged by its predecessor's holdout (ADR-0045, phase 3c). Preflight freezes each resolved holdout definition (store, commit, declaration, digest) in the ledger, and a successor intent (`--rerun-verify`, `--widen-scope`, `--successor-contract`, `review-parts`) uses its predecessor's frozen definition for every holdout name the predecessor had, without a fresh machine.toml lookup or `ls-remote`. When machine.toml would now resolve a name to another digest, the run's events carry `holdout_definition_changed` naming both digests and the frozen one still judges. A name the predecessor did not have resolves from machine.toml as before. The ledger moves to schema v43 (the `holdout_definitions` table, expand-only); a relais from before schema 43 cannot read the upgraded ledger, so before upgrading stop the coordinator and copy the ledger with `sqlite3 <state>/ledger.sqlite ".backup <file>"`. A `kind: verify` whose candidate wrote a holdout's overlay ends `failed (holdout_overlay_collision)`, and a decomposed run that ends that way leaves no attempt row unfinished.

## v0.33.0

- The reviewer now also gets adr-lint's candidate lines for the candidate commit: lines a decided code rule may cover that a linter cannot decide alone (decisions ADR-0044). relais runs `adr-lint candidates --base <run base> --head <candidate> --json --max 40` once per candidate commit, and each review part lists only the candidates in its own files.
  - The reviewer rules on each one in a `Candidates:` block: `violation` with a finding, or `fine` with a clause quoted from the rule.
  - The receipt has a new `candidates` field, which is `not_recorded`, `unavailable` or `counted` (listed, violation, fine, undisposed, overflow). Each ruling is also written as an `adr-lint.ruling/1` line in the run's `rulings.jsonl`.
  - This needs adr-lint 0.4.0 or later (`--head`). Without it, or when it fails, the receipt says `candidates missing (…)` and the review runs as before. `RELAIS_ADR_LINT` names another adr-lint program.
- relais's own tests are faster and stricter: the integration tests share one binary, the fork tests no longer wait out the quiet window, and the mutants check fails closed.

## v0.32.0

The relais pane draws one activity row under a running check's output: a spinner that turns on each redraw, and how long ago the last line came (or that none came yet). A check that is still writing and one that stalled no longer look the same (#300).

relais now holds a run to what it was asked, and stops tripping over its own bookkeeping:

- **Declared test evidence needs a test.** On a worker-backed change, a criterion declared `{"evidence": {"kind": "test", "authorship": "model_added"}}` with no test name is met only when the patch adds a test, measured from the run's own starting tree. It is settled before acceptance: a missing test takes a repair, then fails, on single and decomposed runs. Bare-string criteria and verify-only contracts are unchanged. The relais skill tells the orchestrator to declare it.
- **A same-tier repair is not escalation** in the typed-research gate (ADR-0006 amended): a replay accepted after a check or review repair counts as accepted without escalation.
- **A follow-up run is scope-checked against its own changes.** A `from_candidate` run is measured from the merged tree it began from, so its parent's and the target base's paths no longer stop it.
- **Answering an interrupted in-place run frees its worktree** when HEAD moved since it started (the same retire `relais resume --retire` runs); otherwise the command is named.
- **A follow-up run's read hints resolve against the merged tree** its worker sees, so it can name a file only its parent created.

Reinstall the plugin after upgrading.

## v0.31.0

Workers and the reviewer now read the code rules in full (decisions ADR-0043). A worker used to get the constraint ids and an instruction to run `aval rule <id>`, which no worker followed, and the reviewer got each rule's first sentence, so the clauses that make a rule checkable (single-letter names, swallowed errors, unbounded waits) reached neither.

- **Code rules in full.** relais asks aval 1.10.0 for every active constraint with its body in one call. The rules whose file declares `governs: code` go in full into the worker prompt ("code rules in force", 64 KiB, before the task) and the reviewer prompt (96 KiB); other constraints stay the id index and the statements. A rule that does not fit is dropped whole and named on the receipt's `guidance:` line. An older aval, or a decisions pack not yet refreshed with `aval add`, keeps every id in the index and says how to fix it.
- **The reviewer blocks on code rules.** A violation the diff introduces, deletions included, is a finding citing the rule id and `file:line`; violations that were already there are not reported. The reviewer also gets the decisions aval ranks for the changed files, since an applicable decision outranks a rule, and is told when those could not be fetched.
- **Workers hold aval's MCP tools.** `aval_rule`, `aval_resolve` and `aval_relevant` come from the session's aval server; the prompt names the repository by its main checkout and falls back to the `aval` CLI.

Upgrade aval to 1.10.0 and run `aval add` for the decisions pack, then reinstall the plugin.

## v0.30.0

The relais pane draws the live run first. Finished runs fold to one row each (the three most recent, then `+N earlier runs`; a failure reads `FAIL`), so the run in progress keeps its check output however many runs the session has had: with three or more earlier runs, that output used to get no rows at all and only a timer showed. A silent step says `waiting for output`, and the pane never draws more rows than it has, trimming from the top behind an `↑ N rows above` row, so the live run stays on screen without scrolling.

A run now settles three stops itself before asking a person (ADR-0011):

- **Minor review findings get one repair.** Reviewers tag each finding `[blocking|high|medium|low]`. When every finding is `medium` or `low`, a `change` run goes back to its worker once with the findings, and is then checked and reviewed again. Each review keeps its own evidence file.
- **A scope overflow made only of tests is verified with the scope widened.** relais answers the decision itself (actor `relais`) and the plugin launches the widened `verify` successor. `[execution] widen_scope_for_tests = false` restores the stop.
- **A reviewer that ended with no result is retried once.** It is not retried after a cancel or an exhausted budget.

Reinstall the plugin after upgrading.

The CPU-time sample the check heartbeat takes with `ps` is now bounded at 5 s: a hanging `ps` is killed and reaped and counts as no sample, instead of holding the run past its check (#290).

## v0.29.5

The heavy lease's retry of an unreachable coordinator now applies full jitter to each backoff (a random wait in `[0, backoff]`, the backoff still 1 s doubling to 30 s) so runs that lost the coordinator together do not retry together, and gives up after 2 minutes instead of 10, which covers a reply slower than the 5 s request timeout and a coordinator restart or re-election.

## v0.29.4

Every line the coordinator writes to its log (`coordinator.log`) now starts with an RFC 3339 UTC timestamp, and a request that takes longer than 1 s in total logs one `slow request <kind>` line with the milliseconds spent queued for a handler, reading it, waiting for the admission lock, handling it, delivering signals, flushing, and writing the reply, so the next slow reply shows where the time went (#284). The line is logged even when serving fails, such as a reply written to a client that already gave up. The two notes printed on the terminal of the command that starts the daemon keep their old unstamped format.

## v0.29.3

A heavy-lease admission whose coordinator is unreachable (a read timeout, or a refused connection while it restarts) no longer stops the run on the first failure. It retries with backoff (1 s doubling to 30 s) for up to 10 minutes of wall time from the first failure, on the registration made again after `unknown_run` as well, emitting a `waiting_for_slot` event of class `coordinator_unreachable` (position 0, `waited_s` since the first failure) on each retry. A cancel is seen within one poll and withdraws the request. An `AlreadyAdmitted` answer after a retry is taken as the lease; without a retry it is still a duplicate. When the bound is spent the run stops `blocked (admission_unavailable)` with an error naming how long it retried.

The plugin's `mcp__relais__status` without `run` now returns a page, `{runs, more, waiting, next_offset}`, instead of every run in full: at most 10 short entries (run, phase, attempt, cost, outcome state), live or awaiting runs first, `offset` for the next page, and a bad offset refused. One session's call had grown to 54 KB. With `run` the reply is unchanged. The shape without `run` changed from an array to an object, so reinstall the plugin after upgrading (#288).

## v0.29.2

`relais report`'s harness section no longer counts a run as reviewed because it was accepted. A review now reaches a verdict only with a `review_findings` decision or a `checks_and_review_passed` transition, whatever the run ended as. Runs whose reviewer was unavailable and that were then approved by hand used to read as clean reviews (25 on this machine); they now count as reviews with no verdict.

## v0.29.1

A run waiting for its turn on the heavy lease no longer ends `blocked (admission_unavailable)` with "reading the response: Resource temporarily unavailable" when another lease is bound. The coordinator wrote a group binding to the ledger before answering, under a lock every reply took, so while another process held the ledger for its 5 s busy timeout, every request waited behind that write and missed the client's 5 s deadline. Now a request that changed no binding waits on no write, and `bind_group`, and `release`, `settle`, `acknowledge_cancel` and `end_training` (which can give a bound lease back), are answered only once their change is durable and wait up to 30 s for that answer.

## v0.29.0

`relais report` gains a `harness` section (report schema 13): per pipeline step and model, how many reviews reached a verdict and how many of those led to a `revise`, and how many repair attempts turned a failed check green. A review counts once per run, credited to its last dispatch's model; reviews and repairs with no verdict are counted apart. SPEC now states the failure each step prevents (ADR-0042). It is measurement only: a trial still cannot lower review.

## v0.28.1

A `review-parts` answer no longer labels its candidate No in the learning data: it is recorded as a revision, but nobody judged the candidate, so the decision label leaves it out (`Excluded`); every other revision is labelled as before.

## v0.28.0

A review that does not fit asks the orchestrator (plan `2026-10-20-review-over-budget`): a large diff is reviewed again, a launch failure says why, a patch over the review budget stops `needs_decision (review_over_budget)`, and the new answer `review-parts` reviews it in parts; the paragraphs below say each. `runner/mod.rs`, `ledger/mod.rs` and the review module are split into phase modules with no change in behaviour (#270-#273). The ledger moves to schema v42 (tables `verification_snapshots` and `review_parts`, and the successor intent's `review` column). A relais from before schema 42 cannot read the upgraded ledger. Before upgrading, stop the coordinator and copy the ledger with `sqlite3 <state>/ledger.sqlite ".backup <file>"` (`<state>` is relais's state directory, `~/.local/state/relais` by default). To roll back, stop the coordinator again and restore that copy, only with the person's yes.

A reviewer no longer fails to launch on a large diff. The reviewer prompt names the candidate patch (a copy in the worktree's `.relais/review/<run>/candidate.patch`, removed when the review ends) with its size, changed files and diff stat, and the reviewer reads it with `Read` in windows; the constraint statements get their own 32 KiB budget instead of what the patch left. The coordinator raises its per-request cap above 64 KiB for native registration only (to 256 KiB); every other request keeps 64 KiB. A reviewer launch failure now puts its cause in the `review_unavailable` detail and in `events.jsonl`.

A patch too large for one review asks a person. When the candidate patch exceeds the 192 KiB review budget, relais dispatches no reviewer and the run ends `needs_decision (review_over_budget)`; the detail names the patch size, the budget, the number of files and how many parts a review in parts would take (or that a single file exceeds the budget). Before a run stops for `review_over_budget` or `review_unavailable` it saves a verification snapshot (ledger schema v41, table `verification_snapshots`, bound to the candidate, base, contract and policy hashes). `relais decide <run> --answer approve` on such a run, keeping the verification-gap guards, seals a receipt from that snapshot recording `review: not_run (over_budget)` with the patch size, or the unavailable review with its failure detail: the artifact is written to `receipts/<sha256>.json` under the run, then the receipt row, its evidence row and the resolution are one ledger transaction. The receipt row stores `Receipt::hash()` like every receipt, the content address is the artifact's sha256 on the evidence row, and the same bytes are written to `<run>/receipt.json` after the commit. An inspection whose report review is unavailable saves a snapshot too and stays approvable. Approve requires the snapshot's stop reason and candidate to be the decision's and the run's latest; a new attempt deletes the snapshot. A repeated approve whose stored receipt matches the snapshot exits 0 and writes nothing, rewriting a missing `<run>/receipt.json` with the same bytes. A decomposed run is approved against the integration head its snapshot names. Runs already waiting when relais is upgraded have no snapshot: a `review_unavailable` run resolves on `approve` as it did before (no receipt is invented), and a `review_over_budget` run without one is refused by name. `relais report` counts `review_over_budget` runs. A relais from before schema 41 cannot read the upgraded ledger.

A patch too large for one review can be reviewed in parts. `relais decide <run> --answer review-parts` (also an answer of the MCP `decide` tool and the plugin) answers a `review_over_budget` or `review_unavailable` stop with a successor intent, a `kind: verify` of the same candidate with `review: parts`, that the plugin launches: it re-verifies, then reviews the patch cut at file boundaries into parts that each fit the 192 KiB budget, at most 8, one reviewer dispatch per part in order ("part 2 of 5"), each with a 20-minute reviewer timeout (worst case 8 times that). Every part must pass and any part's findings count as in a single review. Each part has immutable artifacts `review-parts/<index>.patch` and one `review-parts/<index>.<dispatch id>.txt` answer per attempt whose hashes and statuses are in a manifest recorded before the next part is dispatched, a failed run keeps the earlier evidence and marks the unfinished parts, an interrupted review in parts resumes past the parts that already passed, a patch that differs from the one checked when the answer was given ends `review_unavailable`, and the receipt lists every part and its verdict. A single file over the budget, or more than 8 parts, is not offered and a direct answer is refused by name before any intent exists; a patch within the budget is one part, a retry of the review. The ledger moves to schema v42 (the intent's `review` column and the `review_parts` table, expand-only); a relais from before schema 42 cannot read the upgraded ledger. `relais report` counts reviews not had by cause.

## v0.27.0

Runs survive a loaded machine (relais ADR-0010): budgets, heavy leases, a disk floor, exhaustion as evidence, pre-existing failures without a wasted repair, visible retries, a heartbeat apart from progress, and cost on the sequenced path; the paragraphs below say each. The ledger moves to schema v40 (tables `group_bindings`, `run_epochs`, `check_disk_growth`). A relais from before schema 40 cannot read the upgraded ledger. Before upgrading, stop the coordinator and copy the ledger with `sqlite3 <state>/ledger.sqlite ".backup <file>"` (`<state>` is relais's state directory, `~/.local/state/relais` by default). To roll back, stop the coordinator again and restore that copy, only with the person's yes.

Cost now travels on the sequenced path, and status reconciles it (SPEC §23, §29). The live run driver tails the seq-less `cost` lines `relais native usage` appends to `events.jsonl` and re-emits each exactly once as a seq'd `cost` event on stdout, rebuilding its offset from the last seq'd line after a resume. `relais native status` gains `revision` (the last `seq` it read) and `current.cost_total` (the ledger's total); the plugin asks at most once at a time per run with a 5 s timeout, applies a reply only when its revision is newer, and replaces its cost with the ledger total instead of adding to it, so replay and reconnect converge. A usage report that names a model but carries no token fields is now priced as unknown rather than 0.

A run now says it is alive while it waits, and says separately whether the wait is moving (SPEC §29). While relais waits on a check, a timer thread emits a seq'd `heartbeat {alive_at, progress_at, signal}` event every 60 s to `events.jsonl` and the protocol stdout. `progress_at` moves when bytes are appended to the check's log, a worker turn or tool event arrives, or the CPU time of the check's process group rises between samples, and `signal` names which; a silent check that computes therefore reads as progressing, and one that sleeps reads `alive, no progress for 14m` in the plugin timeline and pane. The timeline also renders `waiting_for_slot`, `waiting_for_disk`, `flaky` and `resource_exhausted` as text. Command deadlines are unchanged. A reader that does not know `heartbeat` ignores it.

A check can now declare `retry = 1` and every attempt is visible (SPEC §10, §23). A failed check runs once more, each attempt in its own log (`<stem>.log`, `<stem>-retry1.log`); the receipt lists every attempt with its exit and log hash, and a fail-then-pass is a pass marked `flaky`, announced by a new seq'd `flaky` event. A failure that shows resource exhaustion is never retried. relais sets `RELAIS_CHECK=1` in every check's environment, and `scripts/plugin-test.sh` skips its own rerun when it is set, so one context has one retry owner; CI without it keeps the rerun. A policy without `retry` parses, writes back and hashes exactly as before.

A candidate whose failing tests are all failing at the base too no longer spends a repair when the evidence is complete (SPEC §10). When the base and the candidate both wrote a JUnit report for the failing check that parsed, whose `testsuite` totals agree with its testcases, and whose non-zero exit is explained by at least one failing testcase, and the candidate's failing tests are a subset of the base's, and no acceptance criterion names one of those tests or the check itself, the run ends `needs_decision (baseline_failure_not_waived)` with both test lists in the decision. A partial or missing report, a non-zero exit with no failing testcase, a targeted test or check, and a cached base keep today's rule, repairs included. A `JunitReport` in a receipt gains an optional `totals_consistent` field; a receipt without it reads as incomplete.

Exhaustion is now evidence, not a verdict (relais ADR-0010, SPEC §9 and §10). A failed check whose last 64 KiB of output says `No space left on device`, `os error 28`, `database or disk is full`, `Cannot allocate memory` or `os error 12`, or which died on a SIGKILL relais did not send (with the kernel's OOM note when the output shows one), ends the run `needs_decision (resource_exhausted {resource, volume, available, floor, peak_rss})`: the candidate is preserved, no repair or escalation is spent, and the decision says that exhaustion was observed and is not proof the code is innocent. `relais decide <run> --answer revise --rerun-verify` records a `kind: verify` successor intent that reruns the same candidate; `revise` with a changed contract is the other answer. On the base the same failure ends `blocked (baseline_resource_exhausted)` (exit 3), never a red base. A check relais killed on its timeout is never memory, a passing check that prints a signature is still a pass, and a classified failure is never retried. relais's own writes now survive a full disk: it keeps a 64 MiB ballast file (`ballast`, in the state directory) made at the start of a run when space allows; on `StorageFull` or `SQLITE_FULL` in a log, snapshot, ref, patch or ledger write it stops new launches, kills the running check, deletes the ballast, confirms the free space rose, and persists the candidate ref, the transition `blocked (relais_storage_full {volume})` and a `follow-up.json` note, in that order. If the space did not rise or a step still fails, `relais run` exits with the new code 21 and one stderr line naming the volume, and `relais resume <run>` reconciles from the last durable ledger state; the ballast is made again at the next start with room. The new reasons `resource_exhausted`, `baseline_resource_exhausted` and `relais_storage_full` have no ledger migration (a reason is a string), and `peak_rss` is recorded as null until something measures it.

A run now holds a disk floor, and a heavy command is admitted only while the disk stays above it (relais ADR-0010, SPEC §23). `[resources] min_free_bytes` (default 8 GiB) is the number of bytes that must stay available to the user (`statvfs` `f_bavail`) on every volume the run writes: the state directory, the repository, its worktrees and `TMPDIR`, told apart by device. The floor is checked before a command starts and again once its lease is granted, so space that went between the grant and the use queues the command instead of running it. Each check reserves an estimate on its volume while it runs: the bytes the same check label grew its tree by the last time it ran (kept per label in the ledger, schema v40, one new table), 2 GiB until measured. The coordinator grants a lease only if what is available, less the estimates of the leases running on that volume, is at least the floor plus the lease's own estimate; otherwise the lease waits under `disk_wait_seconds` and the total (not `admission_wait_seconds`, and never work), the coordinator says it is the disk that holds it, and the run emits `waiting_for_disk {volume, available, floor, reserved}` every 30 s. When the disk wait is spent the run ends `blocked (disk_low)`. `relais doctor` prints one `disk` line per volume (for example `5.2 GiB available on /data, floor 8.0 GiB, reserved 2.0 GiB (below floor)`). The new setting and the new request field are optional: a machine.toml written before them parses unchanged and is written back without them. Where `statvfs` does not exist (Windows) the space is `unknown` and nothing is ever held back.

Every setup step and check now takes a heavy lease from the machine-wide coordinator, so runs stop starving each other on a loaded machine (relais ADR-0010, SPEC §23). A check has a new `weight` (default 1, refused above `max_heavy_commands`, which now defaults to a quarter of the cores, at least 1) and an `env` table. Time queued for the lease is charged to `admission_wait_seconds` and the total, never to work, and the run emits `waiting_for_slot` every 30 s meanwhile. The admitted command gets `MAKEFLAGS=-j<n>`, `CARGO_BUILD_JOBS`, `RUST_TEST_THREADS` and `NEXTEST_TEST_THREADS` from its weight unless its own `env` sets one; this bounds parallelism and is not a CPU or memory cap. The lease follows the check's process group: if the runner dies, the coordinator stops the group (SIGTERM, SIGKILL after 10 s) and returns the tokens only when no descendant is left. `[resources] shared_host_slots = "<dir>"` makes the lease also take `flock` slot files in amont's host-slot directory, so amont and relais share one queue, and sets `AMONT_HOST_SLOT=held` for the check. `relais doctor` shows `max_heavy_commands` and the slot directory. Heavy leases no longer count against `max_agents_per_run`. The lease identifies a process group by its leader's pid and start time, so a recycled pid is never signalled or waited for, and keeps its tokens while a descendant runs even after the runner gave it back. Group bindings are stored in the ledger (schema v39, new tables `group_bindings` and `run_epochs`; a relais from before v39 cannot read the upgraded ledger, roll back by restoring the ledger from before the upgrade), so a coordinator restart keeps the holds, and a runner whose admit meets `unknown_run` registers the run again once. Heavy lease ids carry the run's start count, so a resumed run never reuses a settled id. The shared host queue is amont's: relais creates neither the directory nor the slot files, counts the `slot-*` files, warns once (`host_slots_off`) when there are none and refuses a weight above their number; with `AMONT_HOST_SLOT=held` already in relais's environment it queues for no slot and passes the variable on. A weight above `max_heavy_commands` is refused when the profile is loaded even with no coordinator, which still applies the parallelism environment.

A run now spends time through four explicit budgets instead of one deadline taken after the baseline (relais ADR-0010, `execution.resource-budgets`). `work_seconds` is the repository's `max_wall_seconds` (still capped by `limits.wall_seconds`, which caps this budget and no other) and covers attempts, candidate verification and review; `admission_wait_seconds` (machine.toml `[resources]`, default 1800) is the cumulative time queued for a lease; `disk_wait_seconds` (`[resources]`, default 600) is the time waiting for the disk floor; `total_seconds` is the new contract field `limits.total_seconds`, an end-to-end cap that defaults to the profile's command timeouts plus work plus both waits. A wait spends its own budget and the total, never work, so a busy machine no longer looks like a slow worker. Every command now starts with the smaller of its own `timeout_seconds` and what is left of each budget that applies to it. The ends are named: `budget_exhausted (wall_clock)`, `blocked (admission_wait_exhausted)` and `blocked (disk_low)` (both exit 3, like every block) and `budget_exhausted (total)`. A queued dispatch that used to end `budget_exhausted` on the wall clock now ends `blocked (admission_wait_exhausted)`. A baseline that times out is still `blocked (baseline_unrunnable)`. Nothing waits for the disk yet: the disk floor and heavy leases are later steps. Both new settings are optional, and a machine.toml or contract written before them parses and writes back unchanged.

## v0.26.0

Revert detection no longer repeats a landing search (ledger schema v38, table `landing_searches`, decisions ADR-0036). A search that finds no landing keeps a cursor, the last first-parent commit on which the patch was checked and did not reverse-apply, and the next pass resumes from it when git confirms it is still an ancestor of the tip; the detection report line adds `N resumed` and `N cursor lost`. A relais from before schema 38 cannot read the upgraded ledger. Before upgrading, stop the coordinator and copy the ledger with `sqlite3 <state>/ledger.sqlite ".backup <file>"` (`<state>` is relais's state directory, `~/.local/state/relais` by default). To roll back, stop the coordinator again and restore that copy, only with the person's yes.

`relais init --detect` asks amont which checks a repository declares as blocking (`amont list --json`, under a 10 s timeout) instead of parsing `amont.conf` itself (decisions ADR-0037). It lists the same `amont.conf: <stage> <name>` lines whether or not the clone has trusted its `amont.conf`, and whatever a machine's `amont.severity.*` overrides say: it reads each line's own `manifest_severity` (amont 1.58.0), or `declared_severity` from an older amont. Without amont on PATH, or when amont cannot answer, relais reads the file itself as before and says so on stderr: `amont not found; reading amont.conf directly (deprecated)`. In `--json` output a proposal gains `notes` (absent when empty) for that line.

## v0.25.0

Revert detection records where a run's accepted change landed (ledger schema v37, table `landings`, decisions ADR-0036), so later passes start the log at the landing instead of searching for it again. The first landing found is kept, and a contained salvage records its candidate as the landing when it is decided. A relais from before schema 37 cannot read the upgraded ledger. Before upgrading, stop the coordinator and copy the ledger with `sqlite3 <state>/ledger.sqlite ".backup <file>"` (`<state>` is relais's state directory, `~/.local/state/relais` by default). To roll back, stop the coordinator again and restore that copy, only with the person's yes.

## v0.24.1

`relais resume --retire` works in a repository that ignores `.relais` (relais's own does). Staging the worktree named `.relais` in an exclude pathspec, and git exits 1 when a pathspec names an ignored path, so retiring an interrupted in-place run failed and every later run in that worktree was refused with `workspace_has_interrupted_run`. The exclude is now left out when `.relais` is already ignored, since `add -A` never adds it then.

## v0.24.0

The baseline cache is now safe to enable: a base is cached only when every one of its checks passed, so a base with any failed check is re-run every time, and the cache version is 5 (version 4 entries, which could hold failures, are never read). The docs now say the cache is keyed by the base tree, not the base SHA. `cache_baseline` stays off by default.

A marker file left by a dead in-place run that relais cannot read is no longer ignored. `relais resume --retire` and `relais doctor` name the file and why it cannot be read (and `resume --retire` exits non-zero rather than saying nothing is retained), and a new in-place run refuses to start on top of it with `workspace_has_interrupted_run`. Delete the file once you have looked at the tree.
- Successor intents are safer to recover: a launch a preflight refuses hands its claim back to pending with the refusal on the intent (ledger schema v35), a claim whose run never wrote a driver pid or whose pid is another process is abandoned once the grace passes, and the plugin relaunches an abandoned intent on every status poll and reports a status it cannot read instead of ignoring it. A refused intent waits 60 s, doubling to 10 min, before it is launched again, and `relais native status` lists it with its refusal and retry time. A relais from before schema 35 cannot read the upgraded ledger (it refuses with `SchemaAhead`); roll back by restoring the ledger from before the upgrade.
- A refused successor intent is no longer relaunched on every status poll: it waits 60 s after its first refusal, doubling to 10 min (ledger schema v36), `relais native status` lists it with its refusal and retry time, and a `run --intent` that fails before its run row exists hands the claim back to pending.

## v0.23.0

An in-place run now gives your git index back. If a worker staged something (its Bash is not confined), relais restores the index byte for byte when the run ends, through git's own `index.lock`; if it cannot, it leaves the index, keeps `<git-dir>/relais-inplace/<run>.index.orig` and says so (`real_index_restored` / `real_index_changed`). The start message now asks you not to stage during a run. `relais resume --retire` with no run id finds interrupted in-place runs in the repository's worktrees (it reports a changed index and its copy, and never restores one after the run died). A fork no longer seeds from a worktree an in-place run holds. `relais doctor` has a workspace line: the mode, why, whether copy-on-write works between the repository and the state directory, and an interrupted in-place run. The baseline cache keeps the base's check outcomes and logs (cache version 4: old entries are misses), so an inspect run's identical candidate re-runs nothing on a hit; logs over 16 MiB leave a failures-only entry. A golden test pins what the isolated path leaves behind (ADR-0009).

## v0.22.0

`/relais-verified-push` lands with `amont land --json` (#249), and a relais worker can no longer publish through `amont land` (the deny floor refuses it beside `git push`). A late Claude Code version probe warns instead of refusing the run (#247), and an advisor's tokens are booked at the advisor model's rate (#246). The skill reaches a session after the plugin reinstall.

A Claude Code version probe that times out no longer refuses the run. Under heavy load `claude --version` could take longer than the 30 s probe timeout, and relais read the silence as an unsupported version, so every `relais run` and `relais dataset replay` stopped. A probe that timed out now leaves the version unchecked: relais warns once on stderr, records an `environment_warning` event (`what: claude_code_version_unchecked`) on the run, and goes on, the hello check still applying; the context manifest's `turn_ceiling` reads `unknown (timed out)`, a timed-out probe stands for five minutes, so one run start waits it out once, and the next use after that asks again, and `relais doctor` reports it as a warning. A version outside >= 2.1.291, < 2.2.0, an unparsable answer, a non-zero exit, silence or a missing binary still refuse.

`/relais-verified-push` now lands with `amont land --json` (amont 1.54.0): it pushes the branch and reads the remote back, and the amont-agent push guards (2.41.0) judge a land as they judge a `git push`. The skill says what each exit asks for (0 is the proof; 4, read `remote_after`; 3, run the printed `git ls-remote` before landing again) and keeps a bare `git push` plus `git ls-remote` where amont or amont-agent is missing or older. The worker deny floor now also refuses `amont land`, which runs `git push` itself: a worker publishes nothing through it either. Reaching a session takes the plugin reinstall.

Claude Code's advisor tool is now counted. When a worker or a session runs with an advisor (`claude --advisor opus`, `advisorModel`), the advisor's tokens appear only in `usage.iterations[]` as `advisor_message` entries, never in the top-level usage relais read, so they went unbooked. relais now books each advisor call at the advisor model's own rate: for a native dispatch from the agent's transcript when it stops, once per call across continuations, with the dispatch's phase; and through `relais usage import` for session transcripts. The worker's model stays the run's model, so an Opus advisor never reads as a model substitution or an alias drift.

A contract can now verify an existing candidate without a worker: `kind: verify` with `candidate: { run }` (or `{ run, index }`) and a `write_scope`. relais resolves the candidate once in preflight to a `ResolvedCandidate` (source run, attempt index, candidate commit, patch digest, source base, target base), stores it in the new ledger table `candidate_inputs` (schema version 33, additive: a new table, nothing rewritten, and a binary from before it cannot read the upgraded ledger) and repeats it on the receipt as `candidate`. It applies the commit the ledger recorded, not the best-effort ref, which it rewrites. A source run that has not ended, another repository's run, and a run with no candidate or whose commit is gone are refused as `candidate_source_running`, `candidate_foreign_repo` and `candidate_missing`; a patch file changed after resolution ends the run `candidate_digest_mismatch`. A conflict, found with `git merge-tree --write-tree` (git 2.40 or newer, checked by `relais doctor`) before the baseline, ends `blocked (candidate_does_not_apply)` naming the files with no command run; otherwise the task tree is checked out from the merge result and goes through snapshot, scope check, verification and review, and a failed check ends `failed` with no repair and no escalation. All of these blocks exit 3. While a run that has not ended references a candidate, its ref and patch files are kept from the release path (`reap::release_candidates`, `workspace::forget_run_candidates`); no command calls that path yet, and `relais resume --retire` and reap never delete candidate refs, so the pin guards nothing today. Every candidate patch is now made with git's diff settings pinned (`diff.noprefix=false`, `diff.mnemonicPrefix=false`, `diff.algorithm=myers`, `core.abbrev=40`, `diff.renames=false`, `--no-ext-diff --no-color`), so its digest no longer depends on the person's git config; a patch file an earlier binary wrote carries short `index` hashes, and a verify of that run ends `candidate_digest_mismatch`. A verify records no routing prediction, and a run whose stored candidate was resolved against another base than its own is refused in preflight, naming both. Learning skips verify runs, and `relais report` counts them as their own kind.

A change can now continue from an earlier candidate, and a `revise` answer can hand its successor to the plugin as a recorded intent. `from_candidate: { run }` (or `{ run, index }`) on a `kind: change` starts the task tree with the candidate applied from the same `git merge-tree` result a verify uses. A conflict does not block it: the tree holds the 3-way result (unmerged index entries and conflict markers, the conflicted paths' stage-0 entries removed first so none survives beside the unmerged stages), the worker prompt lists `conflicts: [{path, ours: target_base, theirs: candidate}]` and says to resolve them first, and the snapshot is refused while a conflicted path still has an unmerged entry or a marker (`unresolved_conflict`, a failed attempt: repair, then escalation); the patch and the scope check stay relative to the target base. `relais decide <run> --answer revise --widen-scope` (on a `scope_exceeded` decision) and `--answer revise --successor-contract <file>` write the answer and a row of the new `successor_intents` table (schema version 34, additive) in one ledger transaction, resolving and pinning the successor's candidate in that same write; `--json` returns `successor_intent`, and the same decide repeated returns the same intent. `--widen-scope` builds the contract itself: the same contract as `kind: verify` of this run's candidate with the write scope plus exactly the out-of-scope paths, which the decision text now lists with `+`/`-` line counts. `relais run --intent <id>` claims an intent atomically (`pending -> claimed`); a second claim is refused `intent_already_claimed` and names the run that holds it, and a claimed intent is handed to a new run only when its run left no row (after two minutes) or its driver process is gone, by compare-and-set on the old run id. The successor's receipt carries `predecessor { run, intent_id, scope_delta }`. `relais native status --session` lists launchable intents as `intents` (only when there are any), and `relais status` and `relais resume` print them; the plugin, which is the only launcher, claims and launches the intent a decide returns, and reconciles pending intents at session start and at each status poll. The decide tool takes `widen_scope` and `successor_contract`; the run tool describes `kind: verify`, `candidate` and `from_candidate`. A binary from before schema 34 cannot read the upgraded ledger.

## v0.21.0

Typed recipes can now be promoted on replay evidence (#242, relais ADR-0006): a research-tier `change` recipe that names task types is promoted only on 14 of its first 15 qualifying replays, a seeded 10% of a promoted type's live runs still go to the implementation tier, and the learn cycle says (never writes) when a promoted type should be rolled back. `relais dataset judge-trial` records a ground-truth verdict on a review-rejected replay, which the gate reads (#243). Ledger step v32 adds the verdict columns. No recipe is promoted by this release.

`relais dataset judge-trial <TRIAL_ID> --verdict pass|fail --note <TEXT> [--json]` stores a ground-truth verdict on a review-rejected replay trial (ledger schema version 32, additive: three nullable `trials` columns; a binary from before it cannot read the upgraded ledger). It refuses, exit 2 and writing nothing, an unknown trial, a trial that was not rejected, an empty note, and a trial already judged the other way; the same verdict again is a no-op. The typed-research gate now counts a rejected replay judged `pass` as accepted, so a type's count no longer understates Haiku when the source Sonnet code has the same defect; `fail` and no verdict still count as a failure, and a verdict changes no other outcome. `relais report --by task-type` shows the count on its replay line (`--json`: `accepted_by_ground_truth`).

A mandatory typed-research gate now sits in the promotion path: `relais recipe promote` (and `recipe evaluate`) admits a research-tier `change` recipe that names task types only when, recomputed from qualifying trials alone (that recipe id, that task type, that arm, the research model dispatched first; invalid and errored trials count neither way), at least 14 of the first 15 were accepted without escalation. A refusal names the gate, the qualifying count and the bar, and `--write` records the authorising trial ids in the ledger (schema version 31, so a v0.20.0 binary cannot read the upgraded ledger).

A promoted typed research recipe now routes live runs (ADR-0006, key `routing.task-type-research`): a `change` whose type a research-tier recipe names runs at the research tier, except that a seeded draw (`rng::exploration_draw("task-type", task, run)`, reproducible for a task and run) sends 10% of its live runs to the implementation tier so a Sonnet arm keeps accruing. The draw and its propensity (0.1) are recorded on the run's first dispatch intent (`task_type_draw`) and in the route's reasons; a replay is never drawn and `relais plan` makes no draw. The learn cycle says once per recipe revision, in its note, that such a recipe is due for rollback, naming the reason and the command `relais recipe rollback <name>` to run (it never writes `relais.toml` itself), when over 10 or more live runs of a type (checked at 20, then every 10; infrastructure stops excluded) the Wilson 95% lower bound of acceptance without escalation falls below 0.50, or its cost per accepted task is at or above that type's Sonnet median (the drawn arm's from 5 runs, else the ledger's history of that type on the implementation model).

## v0.20.1

Fixes the release build of v0.20.0 (#239), which never published: the copy-on-write clone call was typed for glibc and did not compile for `x86_64-unknown-linux-musl`. v0.20.0 was tagged and its release workflow failed before publishing anything, so v0.20.1 is the first release with local workspace reuse; read the v0.20.0 notes below for what it brings. It also carries #240.

Workers no longer spend the run's wall budget on the full verification: the worker prompt and every `relais-worker-*` agent now say that relais runs the verification profile's checks after the worker finishes, so the worker runs only focused tests for what it changed.

`make check` no longer goes red when the plugin tests fail only with `timed out after 5000 ms` under machine load: `scripts/plugin-test.sh` reruns the suite once in that case, and exits non-zero at once on any other failure.

## v0.20.0

Local runs reuse the caller's workspace (#237, relais ADR-0008): a fork seeds `node_modules` and `target` copy-on-write instead of installing them again, and a run in a linked git worktree edits it in place. After upgrading, reinstall the plugin and run `relais coordinator stop`; a run then uses `auto` with no setting, and `CI` or `RELAIS_WORKSPACE=isolated` keep full isolation.

Local runs reuse the caller's workspace (relais ADR-0008). The default is local; a server or CI keeps today's isolation (`CI` set, `RELAIS_WORKSPACE=isolated`, or machine.toml `[workspace] mode = "isolated"`).

A run in a primary checkout forks it and clones the caller's ignored `node_modules` and `target` copy-on-write instead of installing them again: seconds and almost no disk, where a happier run cost 6.5 GB and 10-25 minutes per tree. On a filesystem that cannot clone it says `workspace_cow_unavailable` and installs as before. A setup step that declares `reuse = { inputs, outputs, verify }` is skipped when its recorded result matches and its outputs verify; no other step is.

A run in a linked git worktree edits that worktree in place (`relais run --workspace in-place`, refused in the primary checkout). It holds a lock, takes uncommitted work into its start snapshot, leaves an accepted change applied, and otherwise restores the tree; `relais resume --retire <run>` finishes a run that died. The plugin's run tool takes `workspace`.

The baseline cache is keyed by the base's tree, not its commit, in every mode (entries from earlier versions miss once). A machine.toml with `[workspace]` cannot be read by v0.19.0; it is absent unless you set it.

`relais resume --retire` now also removes a decomposed run's package verification checkouts (`runs/<root>/packages/verify/<child>/`), and reports a kept checkout's modified files as repo-relative paths.

## v0.19.0

A repository is trusted once (#234, relais ADR-0007), and the replay tool can hand a program design to the Haiku + design arm (#233). After upgrading, grant each repository once with `relais trust grant --reviewed-by <name>` (or the plugin's trust tool); existing grants keep working for their exact policy. Reinstall the plugin as for v0.12.0 and restart sessions, so the trust and replay tools are current. Rollback to v0.18.0: remove `[trust_repos]` from machine.toml and restore the ledger from `ledger.sqlite.bak-v30`.

A repository is now trusted once (relais ADR-0007): `relais trust grant --reviewed-by <name>` with no `--key` grants the repository in machine.toml's `[trust_repos]`, and every policy of it runs under that grant, candidate recipes, replays and live-trial arms included. When the commands relais would run change (verification setup and commands, integrations), the first `run` prints `relais: commands changed in relais.toml since <date>:` on stderr and records `commands_changed`; it never blocks, and model, tier or recipe changes say nothing. `plan`, `doctor` and `trust show` show a pending change without consuming it, and a replay neither says nor records one. Grants made before this release keep admitting their exact policy; `--key` still writes one and says it is deprecated, and `relais doctor` counts the legacy grants matched in the last 30 days. The plugin's trust and onboard tools grant the repository and return ready without asking when it is already granted. Ledger step v30 records each run's trust status and writes `ledger.sqlite.bak-v30` first. Rollback: remove `[trust_repos]` from machine.toml, restore the ledger from `ledger.sqlite.bak-v30`, and re-grant with `relais trust grant --key`.

The replay tool takes an optional `design` (an absolute path to a markdown program design) and passes it to `relais dataset replay --design`, the input of the Haiku + design arm.

## v0.18.0

Tasks carry a type, contracts may name a program design, and replays can measure Haiku per type, with and without a design (#231, the task-types plan's PR 1); live routing is unchanged. Upgrade before running relais in this repository: its `relais.toml` now seeds typed recipes that v0.17.0 refuses to load, and its authority hash changed, so re-grant its trust. Reinstall the plugin as for v0.12.0 and restart sessions, so the run tool lists the task types.

Every task can now carry a task type (phase 1 of the task-types plan, `docs/plans/2026-10-12-task-types.md`). A contract may declare `task_type`, one of `report`, `mechanical`, `pattern`, `review-fix`, `feature`, `refactor`, `ui` or `infra`; any other value is refused naming the eight, and a contract without one hashes exactly as before. The type is stored with the task (ledger step v29: `tasks.task_type`, `task_type_source`, `taxonomy_version`), and `relais report --by task-type` groups cost, acceptance and escalation by it (arms per tier in `--json` only). The run tool's contract description lists the types from an exported `TASK_TYPES`, pinned to the Rust list by tests, and the relais skill tells the orchestrator to declare one: after upgrading, reinstall the plugin as for v0.12.0.

A contract may also name a `design`: a repo-relative markdown file of at most 16 KiB, read at preflight from the base revision (never the working tree), refused inside the write scope or when missing or oversized, put verbatim in the worker's context package, counted in `package_bytes` and recorded as `design_sha256` in the manifest. The reviewer is handed the same design.

`relais dataset export-tasks --out <file|->` writes the recorded tasks as JSON lines (objective, scope and acceptance, no file contents; a file is mode 0600, a closed pipe ends quietly) and `relais dataset import-task-types <file>` stores a classifier's labels in one transaction: a file with any bad row is refused whole (exit 2, `<file>:<line>: <reason>`), a declared type is never overwritten, and importing again changes nothing.

A recipe in `relais.toml` can now be narrowed by task type and by design (phase 2 of the task-types plan). `task_type = ["feature"]` covers only tasks of the listed types, and `requires_design = true` only a contract that names a `design`; a recipe naming the task's type is preferred over one that does not, whatever the revisions. A candidate revision may add a `task_type` list, never widen one. This repository's `relais.toml` seeds `change-<type>` for each type and `change-<type>-designed` for feature, refactor and pattern, all at the implementation tier, so routing is unchanged. A research-tier `change` recipe that names task types is admitted only under replay admission (`relais dataset replay`); live routing, `recipe evaluate` and `recipe promote` refuse or ignore it, and one without `task_type` is refused everywhere.

`relais dataset replay --design <file>` hands the replayed arm a program design read from disk (at most 16 KiB, refused before anything runs when missing or oversized): the design goes into the worker's context package only, the trial's contract hash stays the source run's, and the trial records the design's sha-256. Each replay checks itself: a replay whose first attempt ran another model than its arm's, or whose design disagrees with the arm's `requires_design`, is recorded `invalid` and is never evidence, while an arm attempt that escalated stays the arm's failure. `--dry-run` names the arm's recipe, tier and model (the research recipe for a typed change) and the task type, and every spending replay prints one start and one end line on stderr (type, task, outcome, dispatched model, cost, wall time, load at start). `relais recipe evaluate` treats each candidate recipe as its own arm: trials are kept one per task within each arm, never across arms, each arm is reported on its own, the paired-task gate counts each arm's own tasks, and invalid or design-mismatched trials are set aside and counted. `relais report --by task-type` adds a replay line per type, with the arms split by design presence in `--json`.

## v0.17.0

relais starts collecting the labels its decision advisor will learn from (#229): every answered decision gets a yes/no label from what happened to it, relais detects reverts in git itself, and the orchestrator records the reverts and fixes it makes through `mcp__relais__feedback`; `relais report` shows the counts and when training can start. Breaking: `relais report --json` replaces `advisor_data` with `decision_labels`, and `relais feedback --actor` takes only `orchestrator`, `person` or `person-via-orchestrator`. After upgrading, reinstall the plugin as for v0.12.0 and restart sessions, so the feedback tool exists.

The session router's classifier sends its system prompt without a prompt-cache mark. Marked, it wrote about 930 tokens to the cache on 311 of 340 calls, billed above plain input, and read anything back on 11.

The plugin gains `mcp__relais__feedback`, which lets the orchestrating session record that it reverted, fixed or found a regression in an accepted change (actor `orchestrator`, proven by the session nonce on stdin), and an `accepted` outcome message now ends by telling it so.

Decisions now have a label rule (`DECISION_LABEL_POLICY_VERSION` 1): each answered review or decision is yes, no or excluded with a `label_source`, the outcome outranking the answer, and `relais report` (schema 12, `decision_labels` replaces `advisor_data`) counts yes and no by source, projects the date the 30 yes and 30 no test floor is reached, and shows how far the orchestrator's reported reverts agree with the ones git shows. `relais feedback` gains `--json`, `--proof-stdin` (a verified plugin nonce stores the outcome's `source` as `orchestrator`, else `cli`) and a typed `--actor` (`orchestrator`, `person`, `person-via-orchestrator`). Breaking: `relais report --json` drops `advisor_data` for `decision_labels`, and `relais feedback --actor` refuses the free-text actors it used to accept (an old spelling names its replacement). `[learning] revert_detection_off = true` turns revert detection off.

relais now records a `reverted` outcome itself (`source = detected`) when git shows an accepted change landed and was undone within 30 days, which labels that task's run a failure (label policy version 4).

## v0.16.1

With several Claude sessions open, a quiet check that passed could be
drawn as a kept failure (#219). Each session runs its own watcher over the
same directory, and the first watcher to see an ended entry deleted it. The
others then took the run for killed. Now each watcher announces an end once
and holds it, and an ended entry is deleted only once it is older than
60 s. The plugin runs `relais` from PATH, so it needs no reinstall. A
session picks up the new watcher when it next starts.

A model name that is empty or only whitespace now counts as no model (#220): it is unverified rather than substituted, stored as NULL, and never becomes what an alias runs as.

## v0.16.0

An agent-run quiet check now shows live in the pane (#211).

- Since amont 1.50 and amont-agent 2.35, a check an agent runs is quiet: its
  output goes to a log and the agent sees one line.
- With amont ≥ 1.51 and amont-agent ≥ 2.37, each such run also writes an
  active-run entry (`docs/quiet-runs.md`).
- The plugin spawns `relais quiet watch --protocol` to read those entries.
- The pane draws each run below the relais runs: tool · check · elapsed,
  then its last lines. It shows only this session's runs.
- A run that passes drops off when it ends. A run that fails stays until the
  same check runs again.
- The pane opens itself once a run has lasted 1 s, and the status line lists
  quiet runs.
- To get the pane, reinstall the plugin:
  `relais install --claude --user --write`.

relais learns from what it actually routes: subagent spawns are explored,
a replay adds an arm observation to the dataset instead of removing one,
and the report shows the test split across quality floors (plan
`docs/plans/2026-10-11-learning-faucet.md`). No ledger step.

- The session router's exploration draw now applies to a table-routed
  subagent spawn as well as a main-session new task, inside the same
  envelope and rate: never a pinned type, a model the person named, an
  abstention, or a spawn whose lowered model is excluded (then nothing is
  drawn). The draw is keyed by the subagent task's id, minted before the
  spawn, which the `decision` and `task` records share; a drawn spawn keeps
  its lowered floor for its own re-runs. Strata carry the relation (`main`
  / `sub`) so the two are never pooled; one stop rule still ends both.
  `relais report` labels the rows, adds a legend, and reads
  `no projection: 0 of 20 drawn tasks` or `N of 20 drawn tasks, 20
  projected <date>`; `--json` strata carry `relation`. Reinstall the plugin
  (`relais install --claude --user --write`, `relais coordinator stop`).
- Dataset version 6: a `relais dataset replay` run is an arm observation of
  its task, never a later attempt at it. A version-5 build let the replay
  supersede the accepted source run and then excluded the replay itself,
  leaving the task with no example; now the source keeps its example and a
  settled, non-errored replay with a trial row naming it (ledger v17 or
  later) joins beside it, in the same family, with the recipe its trial
  names. Examples carry `task_id` and `origin` (`live` / `replay`), and the
  dataset reports its `counterfactual gap`: accepted tasks with no
  observation one tier cheaper, with the estimated cost of replaying them
  (`cost unknown`, never `$0`, without a priced run). Rebuild with `relais
  dataset build`. An installed 0.15.0 given a version-6 dataset file reads
  it as before and ignores the fields it does not know (`relais train` has
  no dataset-version check; `learn cycle` builds its own dataset anyway).
  The label policy is unchanged (version 3).
- `relais evaluate` and `train` report a floor sweep: the test split at
  every quality floor from 0.50 to 0.95 (and the configured one), as
  supported tasks, acceptance, mean cost and abstention. The gate still
  measures the configured `[routing] quality_floor` alone. The gate's
  `test_records`, `supported_test_records` and `abstention_rate` now count
  TASKS, not records: a source run and its replay make one selection and
  one abstention unit. The numbers are identical on a dataset without
  replay examples; `EVAL_SCHEMA_VERSION` stays 4, so an artifact awaiting
  promotion is not stranded.
- `relais report`'s learning section gains, from the latest cycle's
  artifact: examples by origin, the counterfactual gap (two lines, the
  command on its own line), and the floor sweep (at most five rows around
  the configured floor, which is named). When the artifact is missing or
  unreadable the section says `floor sweep: unavailable (reason)`; when it
  predates the sweep, `not in this artifact; run relais learn cycle`. New
  `--json` keys (`relation`, `floor_sweep`, `examples_by_origin`,
  `counterfactual_gap`) are additive and `null` when unknown, never 0.
- A run refused because the Claude Code version could not be read now says
  why the probe failed (timed out, killed by a signal, exited non-zero)
  instead of "`claude --version` printed nothing". The release scenarios no
  longer SIGKILL the process group of an agent reaped earlier, whose pid
  the system may have given to another process, such as another
  scenario's probe.

## v0.15.0

Status is scoped to the session, orphaned runs are reaped, a run can be
cancelled from the session, and cost is booked every turn (#208).

- Ledger schema 28 (v28). An older binary refuses it: run `relais coordinator
  stop` before using the new binary, so no old daemon keeps the ledger. The
  step only adds three nullable columns to `runs`; to be able to go back to
  0.14, back the ledger up first, and restore that copy with the old binary:
  `sqlite3 ~/.local/state/relais/ledger.sqlite ".backup ledger-v27.sqlite"`.
- `relais native status --session <id>` lists the runs started from that
  Claude Code session (`{"runs":[…]}`, newest first, at most 20). The
  plugin's `status` tool and `/relais-status` use it, so a fresh session no
  longer adopts another session's latest run; a run of another session is
  returned only when asked for by id, marked `foreign: true`. `native status`
  with no flag still means the latest run on the machine.
- A run whose driver is gone is marked interrupted by the daemon, with a
  reason sentence the status reply shows; a live run silent for 10 minutes
  shows "no events for 12m".
- `relais native cancel --run <id> --session <id>` and the plugin's
  `cancel` tool cancel a run: exit 0 when cancelled, reaped or already ended,
  11 for a run of another live session, 10 for an unknown run.
  `relais coordinator cancel --run` on a run not on record now exits 10.
- `relais native usage --dispatch <id>` books an agent's cumulative usage
  after every turn, so an agent that never stops still has a cost; a model
  without a price reads `unpriced (<model>)`.
- The daemon writes its own log, `coordinator.log` in the state directory, one line per reap.
- On Windows, where relais cannot read a process's start time, a run whose
  driver died is reaped by the silence rule (the attempt's wall time plus 15
  minutes) rather than within one 15-second tick.
- `relais native review-outcome` reads amont-agent's merge rows: a fallback
  subagent's verified row becomes its router task's outcome (written only
  over an unknown one, so a second ingest changes nothing), and the summary
  and the report's Reviewers section carry the merge counts (#207).

## v0.14.0

The orchestrating session answers decisions and says who decided (#202,
ADR-0004): a `mcp__relais__decide` tool, a typed actor on every answer, a
plugin proof of its own calls, and ledger schema 27 (back it up: an older
relais then refuses the ledger).

The orchestrating session answers decisions, and says who decided
(ADR-0004). The plugin gains `mcp__relais__decide`; an outcome waiting on a
person now ends with the step that records its answer. `relais decide
--actor` takes `orchestrator`, `person` (only from a terminal) or
`person-via-orchestrator` (with `--person-quote`); an old spelling is
refused naming its replacement, and the orchestrator never signs off a
human criterion. `--json` prints the answer or `{error, exit}`. Ledger
schema 27 maps every earlier actor spelling, keeps the original in
`actor_raw`, stamps old rows `recorded_via = legacy`, and first writes
`ledger.sqlite.bak-v27` with `VACUUM INTO`; a binary older than this
release then refuses the ledger, and going back means restoring that
backup. The plugin proves its own calls with a per-session nonce on stdin
(`recorded_via = plugin`); this is tamper-evidence, not prevention. The
learning label policy is version 3: an orchestrator's approval and its
contained salvage are counted apart from the person's. `relais report`
(schema 11) prints the decision advisor's data gate. After upgrading,
reinstall the plugin as for v0.12.0 and restart sessions, so the decide
tool exists.

## v0.13.0

Workers see the repository's rules: a relais worker now gets the active
constraint index and the decisions aval ranks as relevant, the reviewer the
full constraint statements, without a contract naming them (#203). Plan
reviewers get an outcome (#201), and a run survives a host suspend mid-attempt
(#200).

Plan reviewers get an outcome. `relais native review-outcome` reads the
ledger `amont-agent plan-review record` writes (amont-agent after 2.33.1),
labels each reviewer `clean`, `miss` or `unknown` into a new
`review_outcomes` table (ledger schema 26), and `relais learn cycle` runs it
first, as a note that never fails the cycle. `relais report` and `--json`
gain a `Reviewers` section: per class, the labelled reviews, clean, miss,
unknown and tokens by model. The ledger is refused (exit 3) when it is a
symlink, someone else's, or open to group or other. Nothing routes on these
labels yet.

Workers, planners and reviewers now see the repository's aval guidance
without the contract naming it. A worker prompt carries the index of active
constraint ids (with the `aval rule <id>` line) and the decisions and rules
aval ranks as relevant to the write scope and objective; the planner gets
the ranking; the reviewer, which cannot run aval, gets the full statement of
every constraint. Guidance is advisory and never blocks a run: a missing or
failing aval is a recorded gap (`guidance:` line in the receipt, only when
there is one), it has its own 16 KiB budget, and it never counts toward a
sizing problem. `architecture.keys` stays the binding way to depend on a
decision.

## v0.12.1

Runs that died stop holding their worktrees: relais reconciles them itself
at session start and frees the disk they held (#197, #198). After upgrading,
reinstall the plugin as for v0.12.0 so the session-start sweep runs.

`relais resume --retire [--all|<run>]` also removes the verification checkouts
(`<state>/verify/<run>/verify-base` and any per-attempt one) a run left behind
when it died mid-verification, which were never listed before. They hold no
work, so nothing is exported; a terminal run whose dispatches are provably
dead loses them, a checkout with a modified tracked file is kept and reported,
and a run that is not terminal keeps them. Each removal prints the run, the
path and the bytes reclaimed.

Runs whose driver is gone no longer sit `running` for ever. A non-terminal run
whose `events.jsonl` has been silent for longer than its attempt wall time
plus 15 minutes is moved to `interrupted` (reason `driver_gone`) by
`relais resume <run>` or `relais resume --retire [--all]`, and with
`--retire` its worktree is retired, tracked work exported first. A run with
a live worker process is never interrupted, and the wall time is read from the
run's own repository. `relais coordinator cancel --run` of a run with no bound
worker process interrupts it only when it is also orphaned, and otherwise
leaves it to its driver. The plugin runs
`relais resume --retire --all` detached at session start, logging to
`resume.log` in the state directory. `relais resume` gains `--log <file>`.

## v0.12.0

relais starts learning: it retrains itself on a schedule and says why it has
not promoted anything yet, the session router collects outcomes and seeded
exploration it can learn from, and classifier calls are kept locally to
train a local model on (#195).

**After upgrading, run `relais install --claude --user --write` (it also
records automatic promotion; `/relais-learning off` turns it off), then
`relais coordinator stop`, and restart your Claude Code sessions**: a brew
upgrade does not update the installed plugin or the running coordinator.

**Upgrading migrates the ledger, and an older relais then refuses it.** This
release adds ledger steps (learning cycles, salvage containment, router
evidence, exploration stops, classifier calls). v0.11.x opening a migrated
ledger exits 1 with `a newer relais wrote this ledger`; it reads nothing and
writes nothing. To be able to go back, copy the ledger before upgrading:
`sqlite3 ~/.local/state/relais/ledger.sqlite ".backup ~/.local/state/relais/ledger.sqlite.bak-v0.11"`.
To downgrade, run `relais coordinator stop`, install v0.11.x, and restore that
copy over `ledger.sqlite`; everything recorded since the upgrade is lost.

The session router gets real outcome evidence.

- The learning report shows an interrupted cycle again (only `--if-due` skips
  it); a malformed `relais.toml` is logged to `--log`, recorded as an `error`
  row and exits 1; a fatal `git apply` error is `Unreachable`, not
  `Rewritten`; artifact retention runs even when the datasets directory
  cannot be read; the quality-floor note appears only where the default
  floor is used, and says whether the report is missing or unparseable.
- The learning cycle's `--if-due` check ignores a row that never finished
  (a killed cycle) or that the next cycle closed as `interrupted`, so such a
  row no longer makes it answer "not due". A malformed `relais.toml` now
  fails the cycle instead of being replaced by the default policy, salvage
  containment reports why it was unreachable, and the plugin notes a
  promotion before it starts its own cycle.
- Lint, build and type-check commands (`cargo clippy|check|build`,
  `pnpm|npm run lint|build|typecheck`, `tsc`, `go vet|build`,
  `golangci-lint run`, `ruff check`, `mypy`, `pyright`, `make lint|build`)
  now count as checks, each recorded with its kind (`test`, `lint`, `build`).
- New read-only `relais native gate-stamp --cwd <repo>` reads amont's gate
  stamp on the current tree. At a task's end the plugin turns a stamp made
  inside the task's window into an `amont-gate@<tree>` check.
- A subagent task that ended before its parent takes the parent's outcome
  when its own is unknown (`outcome_source = parent`).
- A correction now records its task as `corrected` at once, so a session that
  dies before the task ends no longer leaves a correction with no task.
- Each routing decision records the capability table's version. The ledger
  migrates to schema 23 (additive columns).
- Seeded downward exploration: at a main-session task start, outside the
  hold-out and in mode `on`, a draw below `epsilon` starts the task one tier
  lower (never below research, never for continuations, corrections or
  subagents). The draw is defined once for Rust and the plugin, and each
  decision records `explored`, `propensity`, `draw` and `would_pass_gate`.
- Automatic stop rule: once 20 explored tasks have strong outcomes, if their
  corrected share exceeds the undrawn tasks' in the same strata by more than
  15 points, `router-state` serves `epsilon = 0` and the ledger records the
  stop with its counts (schema 24, additive).
- `relais report` shows, per stratum (kind, difficulty band, scope), drawn and
  undrawn tasks with strong outcomes, both corrected shares and the projected
  date the busiest stratum reaches 20 drawn tasks; also in `--json`.

The session router keeps its classifier calls to train a local model on (relais ADR-0002).

- The plugin sends a `classification` record for every classifier call, prompt or spawn: the exact input (at most 3 KB), the parsed answer with every field, the prompt version, whether it parsed and the latency. relais writes the input text to a local day file (`<state dir>/classifier/<YYYY-MM-DD>.jsonl`, directory 0700, files 0600), with provider API keys, bearer tokens, private key blocks and long base64 or hex runs redacted, and deletes files older than 90 days when it writes and in `relais learn cycle`. The ledger holds only the text's SHA-256 (schema 25, a new `router_classifications` table).
- `[session_routing] keep_classifier_inputs = false` in machine.toml, `RELAIS_SESSION_ROUTING=off` and routing turned off capture nothing. Upgrade relais before the plugin: an older relais refuses the new record kind.
- New `relais router export-classifier --out <file|-> [--since <date>]` writes the parsed calls as JSON lines behind a header with the capability table and its version, split by time into train, calibration and test. It is the one way the text leaves the machine.
- `relais report` shows how many parsed classifier calls are kept.

A salvaged run can now teach the learner, when its verified patch landed.

- `relais decide --answer salvaged` records whether the run's verified
  candidate patch survives intact in the commit you landed
  (`candidate_contained`). `relais dataset build` labels a salvage positive
  only when the run was raised from `needs_review` with `review_findings`
  and that is true; every other salvage stays excluded, with its reason.
  It backfills older salvages once where the repository and patch still
  exist, and reports how many stayed unknown.
- Each training example records its `label_source`, and `relais evaluate`
  reports acceptance and calibration per source. The label policy version
  is now 2, so datasets and artifacts built before it are distinguishable.
- The ledger migrates to schema 21 (one nullable column on `decisions`) and,
  with the learning cycle, to schema 22.

relais now retrains itself, and says what it learned.

- `relais learn cycle [--if-due] [--json] [--log PATH] [-q]` builds the
  dataset, trains, evaluates and, when you allowed it, promotes. It takes the
  one Training lease without queueing: a second cycle exits 20 and names the
  holder's pid. While agents of another session run it prints `deferred: not
  idle`, writes nothing, and exits 0; `--if-due` also exits 0 when the last
  cycle is under 20 hours old. Each cycle is a `learning_cycles` row, and a
  killed cycle's row is closed as `interrupted` by the next one.
- Installing the plugin records the `[learning]` envelope in machine.toml
  and says how to turn it off. `relais native learning-envelope` writes it
  (`--off` turns it off and stops a later install from recording it again).
  Without it a cycle stops at `awaiting_promotion` and prints the `relais
  promote` line.
- The active artifact is rolled back on its own when a run it routed was
  reverted or had a confirmed regression, or when the 95% upper bound of its
  acceptance over at least 10 routed runs falls below its quality floor.
  `relais rollback` does it by hand. An artifact trained on the data of a
  rolled-back one is not promoted, and nothing is promoted before 10 runs
  have ended since a rollback.
- `relais learn last [--json]` prints the latest row without touching the
  ledger. `--log` opens its file itself (0600, rotated at 1 MiB, one old file
  kept). `relais report` gains a learning section, also in `--json`.
- New exit code 20 (the Training lease is held). The ledger gains the
  `learning_cycles` table (schema 22), an additive migration.

An agent's transcript opens inside the relais pane.

- Each agent row of the pane is now a button, named under it as Claude
  Code's tasks footer names the agent (`relais:relais-worker-sonnet-medium`).
  Clicking it, or Enter on it, shows that agent's transcript in the pane:
  what it was asked, what it said, each tool call with the first lines of
  its result, live while it runs; `[ back ]` returns to the runs. A hint
  under the agents says that `↓ to manage` opens the same agent in Claude
  Code's own view, which a plugin cannot open itself.
- The transcript is laid out in terminal cells: CJK text and emoji take
  two cells each, so they wrap at the pane's edge instead of running past
  it. A long tool call or result line wraps onto more rows before it is
  cut with `…`.
- `make check` passes inside a relais run again: the integration tests no
  longer inherit the run's `RELAIS_HOST`, so relais can verify changes to
  its own repository.
- The pane's agent rows still show at most three agents per run.
- Workers, planners and reviewers can use the LSP tool, and their
  definitions say to find code with it and Read only the range it points
  to. Over 2026-10-01..10, workers made 0 LSP calls against 63 Reads of
  code files (45 of them whole files) and 157 shell greps: `LSP` was not
  among their tools. The advisory agents `relais install` writes
  (`relais-research`, `relais-implementation`, `relais-review`) get the
  same.
- **After upgrading, run `relais install --claude --user --write`, then
  restart your Claude Code sessions**: a running session keeps the plugin
  it started with.

## v0.11.3

An outcome that waits on you says what is true when it arrives.

- A run's outcome message waited in the plugin's queue while the session
  was busy, and went out as written: on 2026-10-09 a run approved at
  11:34 was announced at 11:42 as "This is yours to decide". The plugin
  now checks a `needs_decision`, `needs_review` or `interrupted` outcome
  just before it sends it. If a person answered it since, the message
  says what was answered, by whom and when, and that nothing waits. If
  the check cannot be made, the message goes out as it was (#188).
- `relais native status` carries `current`: the run's state and decision
  as the ledger holds them now, read without creating, migrating or
  waiting more than 250 ms on the ledger (#188).
- An interrupted run whose worker is gone retires its worktree itself,
  instead of keeping it for `relais resume --retire` (#186).
- The status tool returns a run's output lines only when asked
  (`output: true`), so a status call no longer carries a check's whole
  log (#187).
- **After upgrading, run `relais install --claude --user --write`, then
  restart your Claude Code sessions**: a brew upgrade does not update the
  plugin Claude Code loads, and a running session keeps the plugin it
  started with.

## v0.11.2

One run outcome reaches the model once, however long the session's turn.

- The plugin queued a finished run's outcome message again every 100 ms
  while the session was busy: Claude Code holds a plugin's prompt until
  the session is idle, and the pane timer re-entered the sender meanwhile.
  One blocked run was queued 4,168 times and read by the model 3,578
  times once the turn ended. A message in flight now holds the queue.
- **After upgrading, run `relais install --claude --user --write`**: a brew
  upgrade does not update the plugin Claude Code loads.

## v0.11.1

Native runs finish again when the live hook is wired, and the pane shows the
worker working.

- With `relais install --hooks`, a native worker's end reached the hook's
  `SubagentStop`, which released the dispatch before the plugin reported it:
  the run ended `interrupted` with "the coordinator lost native dispatch",
  and a worker that had finished was thrown away. A native dispatch is now
  left to the plugin and the runner.
- The pane draws each tool call of the running worker (`Read src/x`,
  `Bash cargo test`) under its attempt, and the status tool returns them.
- relais's first stderr line (`session: <id> (<source>)`) is a dim footer
  row in the pane, not a red error row.
- **After upgrading, run `relais install --claude --user --write`**: a brew
  upgrade does not update the plugin Claude Code loads.

## v0.11.0

relais is picked up without a command. In any repository, the session's model
routes a bounded task through a supervised run on its own, setting the
repository up the first time with two questions; and relais now picks the
session's own model for each request, moving up a tier when a check fails.

**After upgrading, run `relais install --claude` once.** It refreshes the
plugin and records the session-routing envelope; `/relais-routing off` turns
session routing off, and a later install keeps it off.

### Added

- Zero-setup onboarding. `/relais <task>`, or the model on its own, works in a
  repository with no `relais.toml`: the plugin asks, in Claude Code's own
  dialog, "use these checks?" (what `relais init --detect` found; on yes it
  writes and commits `relais.toml`) and "let relais run these commands?" (on
  yes it records the grant). The model can neither word, answer nor key them.
- The plugin adds one line to the system prompt so the model routes bounded
  implementation and inspection tasks through relais without being asked, and
  writes the contract itself. *Not now* keeps a repository in the session until
  the person asks for relais again.
- `relais trust show` / `relais trust grant`, the only writer of `[trust]`
  tables: it refuses a stale key (exit 18), writes atomically under a lock and
  records the grant in the ledger. `relais init --detect` proposes a
  verification profile by reading the repository's files, running nothing
  (exit 19 when nothing is found).
- Session routing. A haiku call classifies each request (difficulty, scope,
  uncertainty, verifiability) and relais switches the session's model to the
  cheapest capable tier; subagents are routed too, except a model the person
  named and relais's own workers. A failed check after an edit, two failed
  repairs or a correction (`/relais-flag`) moves the task up a tier from the
  next request, at most twice. Built-in prices for current models let it switch
  with no `[pricing]` set up.
- `relais report` gains a "session routing" section: cost per completed task in
  routed versus held-out sessions, with an interval.

### Changed

- A missing `machine.toml` reads as empty, so a fresh machine gets
  `missing_trust_grant` instead of a read error.
- Every run exit reaches the model: the `done` line carries `code` and
  `detail`, a run refused before it starts still sends `done` (`run: null`),
  and a child that exits without one is reported with its stderr.
- The `run` tool takes the contract as an object. The ledger migrates to v20.

## v0.10.1

Fixes after 0.10.0, and `brew upgrade relais` now follows the releases.

### Changed

- Every release tag publishes to the Homebrew tap and then checks that `brew
  install fredericrous/tap/relais` works, as amont's release does. The tap had
  stayed at 0.1.1 because its job waited behind a repository variable that was
  never set; `brew upgrade relais` now follows the releases.

### Fixed

- `relais doctor` fails a Claude Code outside the range the relais plugin is
  tested on (`>= 2.1.291, < 2.2.0`), or one whose version cannot be read, in
  the words `relais run` refuses it with; it used to report any version as fine.
- The relais pane's outcome row names what the candidate changed (`2 files, +5
  -1`) beside the receipt: the run's `outcome` event, and the timeline
  `relais native status` rebuilds from, now carry the change summary the `done`
  line already had.
- `relais install --claude --hooks` on a settings file whose relais hooks run a
  relais binary at another path (an older install, a moved or Homebrew binary)
  points them at this binary in place (`repoint`) instead of adding a second
  set beside them, which ran every hook twice. A hand-formatted file it refuses
  to rewrite now says that the hooks are already there and names the one
  replacement to make, and no longer offers a block to paste.
- A run cancelled while its native agent runs ends `cancelled`, as it should.
  When the cancellation settled the dispatch between two of the backend's
  checks, the run read the vanished record as a lost dispatch and ended
  `interrupted` (seen on macOS CI).

## v0.10.0

relais becomes a Claude Code plugin. Every agent a run dispatches (worker,
repair, escalation, patch review, report review, planner) is a native agent
of your Claude Code session, spawned by the relais plugin, and relais never
launches `claude -p` again. A relais pane, the status line and the outcome
message show every step of a run live. Runs start from Claude Code (`/relais`,
or the `mcp__relais__run` and `mcp__relais__replay` tools); `relais run` from a
plain terminal is refused. relais's own OS sandbox, its headless launch and
the hook-side native path of the previous unreleased version are gone.

**After upgrading, run `relais install --claude --hooks --user --write` once.**
It installs the plugin (`relais@relais-local`) and removes a `WorktreeCreate`
hook an earlier install may have left, which has no code behind it any more
and would stop Claude Code's own isolated agents. `relais doctor` checks both.

### Removed

- relais's own OS sandbox. Every dispatch is a native agent of your Claude Code
  session and runs under that session's sandbox and permissions, so the
  `[sandbox]` section of `machine.toml` is no longer read (it still parses, and
  `relais doctor` says so), and `relais doctor --verify-sandbox` is gone, as is
  the sandbox denial report. Issue #105 (a sandboxed worker binding a local
  port) is dropped with it. Runs recorded under the sandbox still read.
- Headless launching. relais never starts `claude -p` any more: every dispatch of
  `relais run` and of a spending `relais dataset replay` is a native agent
  spawned through the plugin, and `claude --version` and `claude --help` are the
  only `claude` processes relais runs. `relais doctor --probe-hooks` is gone
  (the flag is a usage error), and with it the `hook-compat` finding of
  `relais doctor` and the `make probe-hooks` target; `relais hook --probe
  --record <dir>`, which captures one payload, stays. A run's usage is always
  the price table's estimate. Ledgers written by a headless relais still read.

- Everything that only configured a relais-launched process. `[permissions]
  allowed_tools` in `machine.toml` is no longer read (it still parses, your trust
  grants stay valid, and `relais doctor` says so): a native agent uses the tools
  its agent definition names and the session's permissions. The worker
  environment allowlist and its credential scrub are gone too: the agent inherits
  the session's environment, so a new context manifest records no `worker_env`
  and `env_protection` `session`. Manifests written before still read.
  `disallowed_tools` stays.

- The hook-side native path (#171). The relais plugin spawns, continues and
  stops relais's agents, so the dispatch marker (`[relais-dispatch: <id>]`),
  `hook/native.rs`, `hook/worktree.rs`, the hook's `Rewrite`, `WorktreePath` and
  `WorktreeFailed` answers and its handling of `WorktreeCreate` and
  `SendMessage` events are gone, and the `/relais` skill and the worker
  definitions no longer tell the model to copy a `RELAIS-SPAWN` line. `relais
  hook` given a `WorktreeCreate` or a `SendMessage` call exits 0 with no output,
  and Claude Code makes its own worktrees again. The classic hook is back to
  what it did before #171: admission caps on your own `Agent` and `Task`
  spawns. The coordinator's native registry, the `relais native` callbacks and
  the ledger columns stay.

### Changed

- `relais install --claude` installs the relais Claude Code plugin,
  `relais@relais-local`, which carries the mod, the agent definitions and the
  `/relais` skill (now written for the plugin: start a run with
  `mcp__relais__run`, a replay with `mcp__relais__replay`, follow it with
  `mcp__relais__status` or `/relais-status`, never `relais run` in Bash). The
  plugin is embedded in the binary: install writes a directory marketplace under
  relais's state directory and runs `claude plugin marketplace add` and `claude
  plugin install`, or `marketplace update` and `plugin update` once it is
  installed; the plugin's version is relais's, so every release refreshes Claude
  Code's copy. A `claude` call that fails is reported with its stderr and install
  exits non-zero. `relais uninstall --claude` runs `claude plugin uninstall` and
  `claude plugin marketplace remove` and removes the directory. Install no
  longer writes `~/.claude/skills/relais/SKILL.md` or the per-model worker
  agents in `.claude/agents/`, and removes the ones an earlier relais wrote when
  you have not edited them (an edited one is kept and reported). `relais doctor`
  has a `plugin` finding: ok when the plugin is enabled at this relais's
  version, a warning naming `relais install --claude --write` when it is absent,
  disabled or at another version.
- `relais install --claude --hooks` writes the matcher `Agent|Task` again (not
  `Agent|Task|SendMessage`) on the three tool events and no `WorktreeCreate`
  handler. Installing over a file from the hook-side native path removes
  relais's `SendMessage` matcher and `WorktreeCreate` entry and keeps every
  entry that is not relais's; `relais uninstall --claude --hooks` removes either
  form; `relais doctor` (`hook-wiring`) reports a file that still has them and
  names `relais install --claude --hooks --write` as the fix. A `WorktreeCreate`
  handler with no code behind it would break Claude Code's own isolated agents,
  so run it once after upgrading. The retired wiring is found whatever path
  the relais that wrote it lived at; a settings file install refuses to rewrite
  (hand-formatted) gets the same steps to do by hand. `relais doctor`
  (`hook-worktrees`) names the records the old hook kept under
  `<state>/hook-worktrees/`, which nothing reads now, and the leftover
  `worktree-agent-*` worktrees to remove.
- `relais usage import` skips the whole `subagents/agent-<id>.jsonl` transcript
  of an agent the ledger records as a relais dispatch (`dispatches.agent_id`),
  besides the message ids in `native_usage_messages`, so a dispatch whose
  transcript ids could not be recorded (`rollback_ids_missing`) is never booked
  twice.
- The hook journal no longer records the `worktree` and `native` fields, and its
  `outcome` is never `answered_after_waiting`.

- A spending `relais dataset replay` runs inside a Claude Code session too:
  `--protocol`, started by the plugin's `replay` tool, every dispatch a native
  agent; without the plugin it is refused like `relais run` (`--dry-run` is not),
  and like a run it is refused up front for a model it cannot price. Its `done`
  line comes after the replay trial is recorded and names it (`trial`).
- A `relais run`'s reviewer and planner are native agents too, spawned through
  the plugin like its workers: `spawn` lines with `agent_kind` `reviewer` or
  `planner` and the `relais:relais-reviewer-…` / `relais:relais-planner-…`
  agent types, which the plugin now ships (reviewer: Read, Grep, Glob; planner:
  Read, Grep, Glob, Bash, 8 turns), one per model and effort like the workers.
  A reviewer or planner always spawns fresh; only a worker is continued for a
  repair.
- `relais run` talks to the relais plugin of the parent Claude Code session
  through protocol lines and `relais native` callbacks, and is always native
  for workers. A worker attempt goes out as a `spawn` line (`agent_kind`,
  `relais:` agent type, the attempt's worktree as `cwd`, no marker in the
  prompt), a repair on the same model as a `continue` line, a cancelled
  attempt as a `stop` line, and every run ends with one `done` line (outcome,
  receipt, and the candidate's files changed, insertions and deletions). The
  `RELAIS-SPAWN` and `RELAIS-CONTINUE` text lines are gone. See SPEC §23, §29.
- A native attempt's usage is the usage the plugin reports in `stopped`, priced
  with the machine's `[pricing]` table as before. The agent's transcript is read
  for message ids only, recorded in `native_usage_messages`; when it is missing
  the usage is booked anyway and the run emits a `rollback_ids_missing` decision.
- `relais run` is refused before anything runs (exit 2) without `--protocol`,
  without `RELAIS_HOST=claude-code-mod`, or when the session's plugin said no
  hello in the last 60 s, and on a Claude Code outside `>= 2.1.291, < 2.2.0`
  (the message names the range and the installed version). A hello that lapses
  during an attempt ends it `interrupted (mod_gone)`. The coordinator's wire
  protocol is now version 5: restart a daemon left running (`relais coordinator
  stop`).
- `--native` and `--native-spawn-wait` are removed; the 120 s spawn wait stays
  internal.

### Added

- `relais native hello|bound|stopped|status`: the short processes the plugin
  calls. `bound` and `stopped` are idempotent; `stopped` before `bound` is kept;
  `status` prints a run's phases, decisions, cost, outcome and at most the last
  40 lines of check output, from its `events.jsonl`.

### Fixed

- An attempt that times out (or loses the coordinator) tells the plugin to
  stop its agent, as a cancelled one did; an agent relais stopped is never
  continued for a repair (its late, empty last turn would have read as the
  repair's end). A stop that could not be sent is said on stderr.
- The plugin says what it could not do instead of dropping it: a failed
  `TaskStop` or agent-list read is a `relais plugin:` line in the run's
  timeline and its status reply (which now carries the run's latest `stderr`
  lines), an unreadable `relais native status` is named in the status reply,
  and a verdict whose submission fails is sent again on the next tick. A
  repair's agent that drops off the list before its status moved is no
  longer reported `failed`.
- `relais resume` reconciles a native run whose Claude Code session ended: a
  native agent has no PID, so it is judged by its session, gone once the
  session's relais plugin stops saying hello (and still live, refused, while
  it says it). It used to refuse for as long as the dead run's coordinator
  seat lasted.
- `relais native status` carries the run's `events` (every one but output, and
  only the newest output lines), so the plugin rebuilds the whole pane after
  `/clear` or `/resume`; it had nothing to rebuild from. `dispatch_ended` names
  its agent, so a repair's second dispatch reads as the same agent.
- The pane marks a verification whose check failed as `FAIL` even when a
  repair follows, titles the repair attempt `attempt N · repair`, and keeps
  one agent row per agent.
- A native attempt whose cost could not be priced is booked as
  `estimated_api_equivalent` with an unknown figure, not as `api_spend`.
- A `RELAIS_STATE_DIR` whose coordinator socket path is longer than the OS
  can bind (103 bytes on macOS, 107 on Linux) is refused with that reason and
  the remedy, instead of "it did not answer within the start timeout".

### Added

- `relais run --protocol` keeps stdout for protocol lines only: one JSON
  object per line, each with a `relais` key, and every other byte the
  process writes (`println!`, `eprintln!`, a panic's message) goes to stderr.
  It is the channel a Claude Code plugin will read; Windows refuses it for
  now (exit 2). See SPEC §29.
- Every run now records its events — phases, dispatches, cost, each check's
  start, bounded streamed output and end, decisions and the outcome — as
  numbered lines in `<artifacts>/<run>/events.jsonl`, with or without
  `--protocol`. A check's output goes into events at most 64 KB per check
  (4 KB per event); the rest is counted, and the full log stays in the
  artifacts directory.
- `relais run --native` refuses up front, `native_unpriced`, when a model it
  can dispatch has no `[pricing.models]` entry (the effective model the ledger
  last saw for the alias, or no price table at all), naming the alias, the id
  and `machine.toml`; a never-seen alias goes on with a warning. If an attempt
  still books a record it cannot price, the run ends `blocked:native_unpriced`
  after that attempt instead of on a `budget_exceeded` refusal: an unknown
  cost settles as the attempt's whole reservation, the run's budget.
- The hook can read and answer native-worker payloads (groundwork for
  native workers; nothing installs the new event yet). It parses an Agent
  call's `tool_input`, `SendMessage` calls, `WorktreeCreate`, and the
  transcript path, last message and `cwd` of a `SubagentStop`. It may rewrite
  a marked spawn's input to what relais asked for (`updatedInput` with no
  permission decision, so the hook still never says yes for the person), and
  `relais::native` defines the `[relais-dispatch: <id>]` run marker.
- The coordinator knows the native dispatches relais asked for, and the hook
  makes a spawn or continuation run exactly as asked (groundwork; nothing
  registers a request yet). A marked spawn or message is claimed once, and
  runs with relais's subagent type, model and prompt (or agent and message)
  whatever the call asked for. It gets relais's prepared tree, binds on its
  `PostToolUse`, and its `SubagentStop` is recorded without settling the
  dispatch. A marked call is refused when the dispatch is unknown, already
  claimed, finished, no longer heartbeated, or the marker is ambiguous, and
  also when the coordinator is unreachable, whatever
  `on_coordinator_unreachable` says; it is charged once, never again under
  the session's own run. A message to relais's worker that carries no marker
  is refused. The coordinator wire protocol is now 4: after upgrading, run
  `relais coordinator stop` once so the next command starts a matching daemon.
- Once relais answers `WorktreeCreate`, it does so for every isolated spawn
  on the machine: an unmarked one gets Claude Code's default tree
  (`.claude/worktrees/<name>` on `worktree-<name>` from HEAD), removed again
  on the agent's stop when nothing changed in it and kept otherwise. A tree
  that cannot be made fails the spawn with the reason, exit status 1.

- `relais run --native` launches each worker attempt as a native subagent the
  parent Claude Code session spawns, and judges it exactly as a headless one.
  relais prints one `RELAIS-SPAWN <json>` line per spawn (or
  `RELAIS-CONTINUE <json>` for a repair that continues the same agent) that is
  exactly the tool input to send; an escalation to another model is a fresh
  spawn. `--native-spawn-wait <SECONDS>` (default 120) bounds the wait for the
  session: no spawn ends the attempt `native_spawn_missing` and the run stops
  interrupted. It needs a parent Claude Code session and is refused without
  one. A native worker's usage is read from its transcript, each message
  booked once, and its cost is an API-equivalent estimate from the machine's
  price table (unknown without one); its dispatch row is `native_run` and
  names the agent. Headless `relais run` is unchanged.

- `relais install --claude` ships the native workers: 19 agent definitions,
  `relais-worker-<model>-<effort>`, for `haiku` (default effort only),
  `sonnet`, `opus` and `fable` (default, low, medium, high, xhigh, max), with
  no `Agent` tool. A `--native` launch of a model with no definition ends
  interrupted with `native_worker_missing`, before anything is printed. A
  native worker's prompt has its own rules (a subagent in the task worktree,
  no sandbox wording). `/relais` now runs `relais run --native` in the
  background and answers each `RELAIS-SPAWN` with the Agent tool and each
  `RELAIS-CONTINUE` with SendMessage, exactly as asked; `relais run --task …`
  stays the terminal and unattended way.
- `relais install --claude --hooks` wires eight events: the tool events now
  match `Agent|Task|SendMessage`, and `WorktreeCreate` joins with a 60 s
  handler timeout. Installing over a file an earlier relais wrote moves
  relais's command off the old `Agent|Task` entry (the entry goes if it held
  nothing else), so `relais hook` never runs twice for one Agent call;
  uninstall removes it from both matchers. `relais doctor` reports a file
  still on the old matcher (`hook-wiring`). Run
  `relais install --claude --hooks --write` after upgrading.

- A native worker's messages are counted once, whichever of `relais run
  --native` and `relais usage import` reads its transcript first. The run
  records the message ids it booked (ledger step v18, new table
  `native_usage_messages`; an older binary does not understand it) and
  removes any `orchestration_usage` row an earlier import made of them;
  `usage import` skips those ids and its summary line says how many records
  it skipped as already booked to a relais run.
- The relais Claude Code plugin (`claude-plugin/`, a Claude Code mod, tested
  on Claude Code >= 2.1.291 and < 2.2.0). It registers a `run` and a `status`
  tool and `/relais-status`, starts `relais run --protocol`, and does what
  relais asks over that channel: spawns, continues and stops native agents
  (each in the directory relais chose), adds each turn's usage and reports the
  dispatch once when its agent's run ends (`relais native bound|stopped`,
  retried until acknowledged), and tells the model the run's outcome. It
  hides relais's agent types, messages and completion notices from the
  model, and shows the run live in a pane and the status line. 19 worker
  definitions ship with it, one per `native::worker_agent_types()` pair.
  Nothing installs it yet: `make plugin` (validate and test, now part of
  `make check` and of CI) is its gate, and it needs `claude` on the PATH.

### Changed

- A sandboxed worker may bind a local TCP port (#105): the worker settings
  set `network.allowLocalBinding`, so tests that start a local server (Go
  `httptest`, envtest, Node test servers) pass inside the sandbox, where they
  failed with EPERM. This covers `0.0.0.0`, so such a server is reachable from
  the LAN while it runs; outbound stays limited to the allowlist. The probe
  gains a `local-bind` step (probe version 7: run
  `relais doctor --verify-sandbox` once).

## v0.9.0

Workers can run inside the OS sandbox instead of a list of allowed command
strings, and an inspection is judged by its report. With `[sandbox]` on, a
worker runs pipes, redirects and `&&` freely inside Seatbelt (macOS) or
bubblewrap (Linux), confined to its worktree and scratch, with credentials
kept out of reach. A refused command shape costs one same-tier repair that
names the rewrite, never the run. An inspection is accepted when a read-only
reviewer finds its report true against the tree, and is never sent to repair
for checks that already failed at the base.

### Upgrading

- **`[sandbox]` is opt-in and off by default.** Enabling it needs macOS, or
  Linux with `bwrap` and `socat`, and Claude Code 2.1.285 or newer. Then run
  `relais doctor --verify-sandbox` (a few cents): a sandboxed worker runs
  only under a recorded verification, and every Claude Code upgrade or
  `[sandbox]` change needs it again (`relais doctor` says why). Verifications
  made by a build before this release are invalid (probe version 6).
- **Allowlist workers no longer see provider credentials:** they launch with
  `CLAUDE_CODE_SUBPROCESS_ENV_SCRUB=1`, so a command the worker runs no longer
  inherits one. relais's own verification commands are unaffected.
- **An inspection costs one more dispatch:** its report review (the worker's
  model, read-only, about $0.04–0.09 measured). `review: off` does not turn it
  off.
- **Additive interface:**
  - receipts gain `kind`, `notes`, `gaps_not_judged` and per-criterion
    `settled_via`;
  - new reasons `shape_refused` and `criteria_unmet`;
  - new usage phase `report_review`;
  - new blocks `sandbox_unavailable`, `sandbox_weakened` and
    `sandbox_unverified` (exit 3).

  Older receipts read as before.

### Added

- `[sandbox]` in machine.toml (#105): OS-sandboxed workers, off by default
  and outside the authority hash. With `enabled = true` the worker launches
  `--restricted`, with `--strict-mcp-config`, the tools Bash, Read, Edit,
  Write, Grep and Glob, its scratch directory as `--add-dir` and `$TMPDIR`,
  and one `--settings` carrying the sandbox, the credential floor and the
  network allowlist; its prompt says pipes and redirects work and where
  scratch output goes. Before any dispatch the run is
  `blocked (sandbox_unavailable)` on a platform other than macOS or Linux, a
  harness older than 2.1.285 or of unknown version, or a Linux machine
  without `bwrap` or `socat`, and `blocked (sandbox_weakened)` when managed
  Claude Code settings, a managed MCP server or `~/.claude.json` would weaken
  the sandbox (an unreadable source counts). The context manifest records
  `sandbox`, `confinement` and `env_protection`.
- Sandbox verification (#105): `relais doctor --verify-sandbox` runs two real
  probe sessions — a sandboxed worker's launch with a planted
  `excludedCommands` project setting, a credential fixture and a synthetic
  secret, and the allowlist launch — judges their transcripts step by step (a
  skipped or altered step is "not run", never a pass), prints both reports
  and the cost, and records a pass only when both hold, keyed by harness
  version, platform, the settings a worker launches with and the managed
  files. A sandboxed worker runs only on a recorded key: without one the run
  is `blocked (sandbox_unverified)` (exit 3), naming the command, and
  `sandbox.verified` in the context manifest carries the key. `relais
  doctor` gains a `sandbox` line (off, verified, unverified, weakened,
  unavailable) and states the scope of the guarantee. The allowlist probe
  judges the environment only, so a machine with its own MCP servers can
  verify; the key ignores the ambient credential names, so a verification
  from a terminal holds in a Claude Code session; a corrupt store fails
  before any session is paid for and shows as `unavailable: <reason>`; probe
  directories are pruned to the three most recent; `projects` entries are
  matched by real path.
- Sandbox denial evidence (#105): every sandboxed worker attempt records
  `attempts/sandbox-denials-<attempt id>.json` (evidence kind
  `sandbox_denials`) from its transcript and scratch files. A `deny network-
  outbound` line inside a `<sandbox_violations>` block is verified; any other
  operation-not-permitted, read-only-file-system, proxy-403 or `bwrap:` line
  is only suspected, since an application can print the same words. Coverage
  says how far to trust an empty report: `complete` only for a fully parsed
  transcript whose every tool call has exactly one result, `incomplete` with
  the reason, `unknown` without a transcript (never a run error). `relais
  explain` prints the report. A redispatch of the same attempt keeps the
  earlier scratch directory as `scratch-<n>` instead of deleting it.

### Changed

- A sandboxed worker refused the shape of a command is repaired, not
  stopped (#167): a refusal the harness words as "can't be checked before it
  runs", "multiple operations", "requires approval", `case_statement`, a brace
  with a quote character or `sleep` is read from the transcript, joined to the
  refused call, and costs one same-tier repair whose prompt names the command,
  the harness's reason and the rewrite (new `shape_refused` reason). It never
  buys a stronger model, and a `relais-blocked:` claim after only such
  refusals no longer ends the run. A reason that is not positively a shape
  refusal, an incomplete transcript and allowlist mode stay blocked as before.
  The sandbox worker rules now also say to edit files with the Edit and Write
  tools and never to start a command with `cd`.
  A shape-refused attempt never enters `verifying`, so the repair report no
  longer counts it as a failed check run; each refusal's command, reason and
  class are kept on the `shape_refused` transition and in the attempt's
  `sandbox-denials` artifact (`refusals`); a tool denied twice is named once
  in the blocked detail; and a repair with both refusals and earlier failures
  carries both addenda.
- An inspection on a red base behaves as on a green one (#167): a check that
  already fails at the base is recorded on the receipt and no longer sends
  the inspection to repair, a gap about the profile's checks is recorded in
  the new `gaps_not_judged` field (also on the pending receipt of a
  sign-off-only inspection) instead of stopping it, an empty final message
  is a failure the worker may repair once (and, with a permission denial,
  "produced nothing"), and a check that fails only on the candidate still
  stops it. The inspect prompt now says the
  final message is the deliverable. Change tasks keep every rule.
- An inspection is judged by its report (#167): one read-only report review
  (research tier, the worker's model, the candidate worktree, tools exactly
  `Read,Grep,Glob` in sandbox and allowlist mode) settles its bare,
  `llm_review` and unnamed-`test` criteria, failing closed on a missing,
  unparseable, duplicated or omitted line, and `review: off` does not turn it
  off (the receipt's new `notes` says so). Each review is kept per attempt,
  and its usage phase is the new `report_review`, not `review`. The reviewer
  is also given the candidate's tracked tree from git (top-level entries,
  directories marked `/`, and up to 400 tracked file paths), because its
  `Glob` cannot see directories and sees untracked ones. A red `check` or
  named-`test` criterion fails the run `criteria_unmet` with no repair; an
  unmet report criterion is repaired once on the same tier, never escalated,
  then fails `criteria_unmet`; a pending sign-off is `needs_decision` listing
  only the sign-offs, and the sign-off re-seal accepts an inspection by its
  recorded settlements. Receipts gain `kind` and each criterion `settled_via`,
  from which independence is derived (a report verdict is not independent);
  older receipts read as before. `LaunchSpec` carries the tool set to request.
- An unverified sandbox now says why (#105): a harness upgrade (`Claude Code
  changed from 2.1.286 to 2.1.288 since the last verification (2026-10-01)`),
  a configuration change at the same version, or `never verified on <platform>`,
  in both the `sandbox_unverified` block and `relais doctor`.

- The sandbox probe also checks the two shapes the worker rules recommend (a
  log redirect read back, a file written from python), so a harness upgrade
  that starts refusing either fails verification (probe version 6: run
  `relais doctor --verify-sandbox` once).
- Sandbox-mode worker rules (#105): files go to `$TMPDIR` by a plain redirect
  or from python via `os.environ['TMPDIR']`, never a heredoc with any file
  redirect or a `{ ...; }` group redirected there (refused on 2.1.289), nor
  the Write tool (it cannot reach the short `$TMPDIR` link); findings go in
  the final message, not a file.

- The sandbox-mode worker rules (#105) name the shapes the harness still
  refuses: `sleep` and polling loops (run the check in the foreground and
  read its log after); awk programs, `sed -i` scripts with `$` and `case`
  statements (use `python3`); and `sh -c` under `timeout` and backticks in
  arguments, which are refused.

- Sandbox denial scanning (#105) skips the results of the file tools (Read,
  Grep, Glob, Edit, Write, NotebookEdit): file contents they show no longer
  show up as suspected denials. Every other tool is still scanned, and
  coverage is unchanged.

- The sandbox preflight judges only the `projects.<path>` entries of
  `~/.claude.json` for the task worktree and the repository root: an
  unrelated project's `allowedTools` no longer blocks a run.
- In allowlist mode (`[sandbox]` off) worker subprocesses no longer see
  provider credentials: the worker is launched with
  `CLAUDE_CODE_SUBPROCESS_ENV_SCRUB=1`.
- A sandboxed worker loads no user, project or local settings, hooks or
  plugins (`--restricted`).

### Fixed

- Sandboxed workers can bind a Unix socket (#158), so relais's own
  coordinator tests pass in a worker's `make check`. The settings grant
  `network.allowUnixSockets` for the scratch directory only, and the
  worker's `CLAUDE_CODE_TMPDIR` (the variable Claude Code honours; it never
  passes the launch's `TMPDIR` on) is a short `/tmp/rl-<hex>` symlink to the
  scratch, removed when the dispatch ends. Claude Code appends
  `/claude-<uid>`, so sandboxed Bash's `$TMPDIR` is `<link>/claude-<uid>`
  inside the scratch: socket paths stay under the OS limit and the denial
  scan sees redirected logs (it reads the scratch and `<scratch>/claude-*/`
  one level down, never following a symlink). A stale link left by a killed
  relais is replaced; `relais doctor` counts dangling `rl-*` links among
  its strays. Claude Code silently falls back to
  `/tmp/claude-<uid>` when the path is too long, so the probe's socket-bind
  step passes only when `$TMPDIR` begins with `/tmp/rl-`, and a fallback
  fails verification. Sandbox verifications recorded before this release
  are invalidated: run `relais doctor --verify-sandbox` again.
- Opening a fresh ledger from several processes at once no longer fails
  intermittently with "database is locked" (#147). The switch to WAL, which
  SQLite refuses without consulting its busy handler, now waits out a
  concurrent opener for the ledger's 5 s busy timeout, with a short capped
  backoff, instead of a fixed count of thread yields.

## v0.8.0

Effort becomes a cost lever beside the model: a repair climbs effort before
it escalates the model, recipes and risk rules can set effort, the learner
chooses a tier AND an effort, and reports attribute every figure to the
effort an attempt requested.

### Upgrading

- **Machine.toml needs an effort catalog before any effort CHANGE can
  route.** Add `[efforts] order` and a `[[efforts.models]]` entry
  (`ids`, `supported`) per model; `relais doctor --effort-template` prints
  the block for the models this machine configures, and `relais doctor`
  shows what is still unknown. Nothing is inferred: an order or a model's
  support that is not configured is unknown.
- **Without a catalog, today's configured efforts keep working** (the
  effort `relais.toml` names for a tier dispatches exactly as before), and
  repairs HOLD their effort: `relais plan` says `repair effort held: effort
  order unknown for <model>`.
- **Once the catalog is configured, repairs climb effort by default**
  (`execution.repair_effort = "raise"`), up to the tier's ceiling — `high`
  unless the machine's `[routing] max_effort` or the authority profile's
  `max_effort` says otherwise — and stay at the ceiling. `"same"` keeps
  today's exact sequence.
- **Recipe `models` blocks are now read**: a covering recipe's
  `models.<tier>` sets the dispatched model and effort, and a model outside
  `allowed_models` blocks (exit 3) instead of being substituted.
- **An unsupported effort blocks instead of being dropped.** A harness
  without `--effort` given a configured effort now stops with exit 3; an
  unknown catalog blocks only effort CHANGES and any new risk floor
  (`minimum_effort`).
- **Retrain learned artifacts.** The artifact schema moved to 6 and the
  evaluation schema to 4 (estimates are per arm, a tier and an effort); an
  existing artifact is refused by version until a new one is trained
  (`relais train`, then `relais evaluate` and `relais promote`). The
  dataset version is unchanged (4).
- **`relais report` JSON is schema 10** (new top-level `repair_outcomes`);
  receipts gain the additive `efforts_used`.
- No authority hash moves (new policy keys are skipped when unset), no
  trust grant needs re-issuing, and there is no ledger migration (still
  v17). New keys, once set, are not understood by an older binary.

### Added

- **Every figure about effort is attributed to what the attempt requested
  (P5).** One ledger reader, `Ledger::requested_effort`, gives an attempt's
  requested effort from its worker dispatch intent: the ladder's effort at the
  intent's rung, else the intent's flat `effort`, else the attempt's usage
  row's `requested_effort`, else `unknown`. `relais report --by effort` groups
  tasks by the effort their first run's first worker attempt requested, so an
  effort id the code has never heard of forms its own cohort. Every report now
  carries `repair_outcomes` (text and JSON): per requested effort, how many
  repairs there were, whether the repair's own verification passed, failed or
  reached no verdict (blocked, crash, cancelled, a decision's reason, a stop
  before the checks ran, in flight, unrecorded), what the repairs cost (an attempt with no usage row is unknown cost,
  never `$0.00`), and, on a separate line, how the runs they belong to
  eventually ended. A receipt gains the additive `efforts_used`, the distinct
  requested efforts of the run's worker attempts in first-use order; receipts
  already stored still parse and `models_used` is unchanged. **The report
  schema version moved 9 → 10** (the new top-level `repair_outcomes` key).
- **The learner chooses among arms, not tiers (P4).** An arm is a tier and
  an effort request (`route::Arm`, labelled `implementation@high`,
  `implementation:not_requested`, `implementation:control_unsupported`).
  `route::learner_arms` enumerates them through the existing rung resolver:
  each effort of the tier model's admissible set is tried as the initial
  rung's start and kept only when it resolves to exactly that effort, so the
  floor, the authority ceiling, `allowed_models` and the unknown-catalog
  carve-out stay the resolver's. `RoutePredictor::estimate` takes the arms,
  `Estimates` holds acceptance and cost per arm, `select_learned` returns the
  cheapest priced arm that clears the quality floor (a tie goes to the
  earlier arm), and `route()` starts the ladder at the selected arm's tier
  and effort; the `learned_artifact` reason names the arm. Inference checks
  each arm's identity (the tier's profile with the arm's effort) against what
  training observed, and the evaluation now scores each candidate arm with the
  identity training observed at its tier, not the test record's own, counting
  a record as evidence only when its tier, model, effort and harness are the
  selected arm's. Recipe, cold-start and conservative-baseline routes are
  unchanged. **The artifact schema version moved 5 → 6 and the evaluation
  schema version 3 → 4 (the dataset version is unchanged): an existing learned
  artifact is refused and must be retrained** (`relais train`, then evaluate
  and promote again).
- **The effort ladder: every attempt the budget can reach gets a validated
  rung (P3).** `route()` now resolves, once, the tier, model and effort of
  the initial attempt, each repair and the escalation, given the budget that
  applies (a package's own attempts, not the root's), and the runner
  dispatches exactly that: the state machine only chooses the kind of the
  next attempt and the ladder index, and tier, model and effort are read from
  `ladder[rung]`. A repair climbs to the next admissible effort within its
  tier's ceiling and stays at the ceiling once there (`execution.repair_effort
  = "raise"`, the default), or keeps the previous effort (`"same"`, today's
  sequence). The key is left out of the authority hash while it is the
  default. Under an unknown effort catalog `raise` holds the configured
  effort for that model; `relais plan` prints `repair effort held: effort
  order unknown for <model>` on stderr for the models the run's ladder holds,
  and `relais doctor`'s effort finding says `repair effort would be held
  (effort order unknown) for: <models>` for every model a repair could run
  at. The ladder is printed one rung per line after `effort:` in
  `plan` and `explain`, carried by `plan --json`, recorded in the run's first
  dispatch intent (each attempt's intent names the rung it ran) and in the
  receipt (an additive `ladder` field, the ladder that ran: the run's own, or
  each package's by id for a decomposed run; older receipts still parse). Falsified:
  keeping a repair at the initial effort failed the route and runner tests;
  turning "no next effort" into no effort failed the ceiling test; both
  restored.
- **Candidate admission resolves the same ladder as routing.**
  `validate_candidate` calls the one function `route()` calls, under the
  incumbent's models, budget and `repair_effort`, and admits a recipe only
  when every rung validates (`LadderBlocked` otherwise), so a candidate that
  moves its covering tier below the escalation tier under a floor is no
  longer admitted and then blocked. A candidate may not change
  `execution.repair_effort`. Falsified: with the ladder check removed, the
  escalation-floor cross-check test failed; restored. Admission judges the
  ladder under the repository's `execution` budget, the one routing reads
  (a recipe's own `execution` block is declared but not yet read), and picks
  the escalation tier with the one function routing uses (the strongest
  eligible tier).
- A budget that ends on the last repair (`max_attempts` = repairs + 1) ends as
  it did before the ladder: the runner takes the escalation tier from the
  route, so the attempt ceiling, not `RepairExhausted`, ends the run.

### Changed

- **A risk floor binds the escalation rung too, instead of blocking the
  route.** The P2 interim rule blocked a route whose reachable escalation
  tier was configured below a floor; the escalation rung is now resolved
  like the initial one, so a tier configured at `medium` under a `high`
  floor escalates at `high`, and only a tier that cannot carry the floor (or
  whose ceiling is below it) blocks, before attempt 1. An escalation tier
  whose model `allowed_models` removed is no rung: the ladder ends before it
  and no other model is substituted.

### Fixed

- **Reviewer independence is the model's, and the candidate carve-out matches
  the model.** A covering recipe can put any allowed model on the worker's
  tier, so a review by a different tier can still be the same model marking
  its own work: `review_candidate` now compares the reviewer's model with the
  one the candidate was dispatched with, and records `reviewer_same_model`
  (formerly `reviewer_same_tier`, still read from old ledgers, the one
  documented legacy spelling). The receipt says so too: a new `review` field
  (`no_review`, `independent`, `same_model`, or `not_recorded` on receipts
  written before it), read from the ledger's review dispatch when the
  receipt is written. Under an
  unknown effort catalog a candidate recipe is admitted only at the model AND
  effort the authority policy configures for the tier
  (`TuningBounds.configured` is tier → (model, effort)), as `route`'s rung
  resolution already required. Falsified: comparing by tier again failed the
  same-model runner test; keying by tier only failed the unit and cross-check
  tests; both restored.
- **The worker prompt also names the edit habits that get refused (#105).**
  Refusals measured before the plain-command rule reached the worker prompt
  included heredoc and inline-script edits and copies to `/tmp`; the three
  runs after it had one refusal, an in-place `sed -i` edit. The rules now
  tell workers to edit with their file-editing tools and never copy to
  `/tmp`.

- **A worker can no longer pick its own model by spawning a subagent
  (#120).** The deny floor gains `Agent` and `Task`; a measured sonnet
  worker had delegated its task to an Opus subagent. `allow_nested_agents`
  is documented as the coordinator's agent-tree limit, not a worker
  permission.
- **The worker prompt tells workers to run plain commands (#105).** No
  pipes, redirects, `;`, `&&`, `$(…)` or `VAR=value` prefixes, since the
  permission matcher refuses them and a refused command forced the
  candidate into review. It also says workers cannot spawn subagents.
- **Every stored receipt parses (#108).** A receipt written before
  `CheckOutcome::ended` existed failed with `missing field ended`. Its
  check end now reads as unrecorded — never as an exit, timeout,
  cancellation or signal — and an unrecorded end never counts as a pass.
  Only deserialization can produce the unrecorded state; a live check
  always records how it ended.

### Changed

- **Effort is data, not a closed `Low|Medium|High` enum (P1).** An effort is
  an identifier (`^[a-z][a-z0-9_-]{0,31}$`, refused with the bad value named)
  that serializes as the same plain string, so the authority hash of every
  existing policy is unchanged — pinned by a golden test on this
  repository's own `relais.toml`. Nothing orders identifiers; ordering comes
  only from the catalog. `TuningBounds.allowed_efforts` is the incumbent's
  set, unordered.
- **The adapter no longer drops an effort silently.** A dispatch that
  requests an effort the harness does not accept (no `--effort` flag, or a
  `--help` list without it) fails with a typed `EffortUnsupported` naming
  effort, model and harness version, and the run ends blocked (exit 3).
  When the help lists no levels the configured effort is passed through, as
  a compatibility carve-out. `Capabilities::supports_effort` became
  `accepted_efforts`: a known set, unsupported, or unknown.
- **`relais doctor` continuation lines are indented under their finding.**
- **The route carries the resolved initial rung, and dispatch uses it (P2).**
  `Route.rung` is tier, model and effort, where the effort is explicit, not
  requested, or control-unsupported — three states, never an `Option`. A
  covering recipe's `models.<tier>` is now READ (its model and start effort),
  so `RecipeSpec::models` is no longer "declared and hashed, not yet read";
  `execution`, `context` and `review` still are. The recipe's model must be
  in `allowed_models` or the route is blocked `model_not_allowed`, never
  another model. The runner dispatches the rung's model and effort for the
  initial tier and records exactly them in the dispatch intent; repairs and
  escalations were unchanged then, and now read the P3 ladder (see Added,
  above).
- **Per-tier effort ceilings are authoritative.** The rung's effort may not
  exceed the smaller of the authority ceiling (`models.<tier>.max_effort`, else
  the top of the authority model's admissible set) and the top of the
  dispatched model's admissible set. Over it, the route is blocked
  `effort_above_cap` (exit 3), never clamped. A recipe changing its start
  effort never moves a ceiling.
- **A changed effort needs a known catalog.** When the dispatched model's
  catalog is unknown, exactly the authority's configured effort still runs as
  today; an effort a recipe or a floor changed is blocked with the
  machine.toml keys to set.
- **Candidate recipes are checked against the routing catalog.** A per-tier
  effort outside the model's admissible set, or above the authority ceiling,
  is `EffortNotAdmissible` (was `EffortNotAllowed`); below the scope's floor,
  `EffortBelowFloor`. A candidate may lower an effort. `TuningBounds` carries
  the resolved catalogs and ceilings instead of `allowed_efforts`, and a
  candidate may not change `max_effort`.
- **`relais plan` prints `effort: <model>@<effort>` after the `route:` line**,
  with the reason when a recipe or a floor set it, and `plan --json` prints the
  route with its rung.

### Added

- **`minimum_effort` on a `[[risk]]` rule and `max_effort` on a
  `[models.<tier>]` profile.** A risk floor binds the initial rung: its effort
  is the higher of its start effort and the floor in catalog order, and a model
  that cannot satisfy it (no effort control, or an unknown catalog) blocks the
  route naming the floor, the model and the admissible set. (The escalation
  rung was first held to the floor by an interim block; the P3 ladder, above,
  resolves it at the floor instead.) A candidate
  recipe that sets no effort under a floor is judged by the same floor check,
  and by the machine's `allowed_models`. `relais plan`'s `route:` line names the
  rung's model. Both keys are
  omitted from the hash when absent, so no existing policy's authority hash
  moves.

- **An effort catalog, and `relais doctor` reports it (P1).** Per
  (harness version, model id), three independent facts each known,
  unsupported or unknown: what the CLI accepts (read from `--help`), what
  the model supports and the order (machine.toml `[efforts]` and
  `[[efforts.models]]`, all optional). The admissible set is their
  intersection in the configured order, cut at `[routing] max_effort`
  (default `high`). A new level such as `ultra` needs no Rust change. The
  `effort` finding prints each policy model's admissible set or which fact
  is missing, with the machine.toml block to paste;
  `relais doctor --effort-template` prints just that block.
- **An acceptance criterion can name the test that settles it (#51).** A
  verification command may declare `junit`, the path of a JUnit XML report
  it writes (cargo-nextest, pytest `--junitxml`, vitest/jest junit
  reporters). A `test` criterion with a `name` is met only when a command's
  report holds exactly that test id as passed; failed or skipped is not met,
  is named on the receipt, and refuses acceptance as a gap naming the
  outcome (a command exits 0 over a skipped test), and a test no report
  holds — or no declared report at all — is a gap naming the test. The
  report that settled a criterion is kept beside the check logs, recorded
  as a `junit_report` evidence row with its sha256, and the receipt names
  it. A declared report that is
  missing or unparseable is recorded on the check (`junit: missing`,
  `junit: unparseable (…)`) and never changes the command's own exit
  status. Nothing changes for a policy or contract that uses neither; the
  authority hash of an existing policy is unmoved. relais's own policy
  does not use it.
- **`relais feedback --outcome not-shipped` (#99).** A person's statement
  that an accepted candidate was abandoned for reasons unrelated to its
  quality. The task leaves the accepted and standing counts, its cost
  stays in the numerator, it is not a regression and not a revert, and
  it is excluded from training. `relais report` prints how many accepted
  tasks were marked never-shipped.

## v0.7.0

### Upgrading

- The ledger migrates to schema **v17** on first open (additive:
  `trials.arms_json` at v16, `trials.arm_run_id` at v17). An older binary
  cannot read it afterwards.
- **Live trials exist but stay off.** `[trials]` in machine.toml now does
  something when `enabled = true`, a `seed` is set, `eligible_kinds` names
  a kind and the daily caps are above zero; every default leaves it off.
  `relais doctor` shows `trials off` until then.
- `relais doctor` gains `models` (alias drift) and `pricing` lines. On a
  machine whose Claude Code moved an alias (e.g. `sonnet` →
  `claude-sonnet-5-5`), expect a `!` naming the switch; figures that
  straddle it mix two models.
- `relais recipe promote --write` / `rollback --write` append to
  relais.toml and never issue a grant: the next `relais plan` blocks on
  `missing_trust_grant` until the printed block is pasted.

### Fixed

- **Replay evidence no longer counts an unchanged incumbent recipe for a
  candidate (#132).** Replay selection used every recipe id of the
  candidate, including the base policy's, so a replay whose arm was an
  unchanged incumbent recipe counted for every candidate built on that
  base. It now uses the same arm ids as live-trial selection (the
  candidate's recipe ids minus the incumbent's, one shared function); such
  replays are excluded from pairing and reported on their own line,
  `replay trials on an unchanged incumbent recipe set aside: N`.

### Added

- **Model-alias drift, in `relais doctor` and `relais recipe evaluate`.**
  When a requested alias such as `sonnet` starts running a different
  effective model (Claude Code 2.1.284 moved it from `claude-sonnet-5` to
  `claude-sonnet-5-5`), `doctor` prints one `models` warning per switch,
  or `no alias drift`. A model that overlaps the current one's span, or
  has a single event, is an anomaly, not a switch. `doctor` also warns,
  once per model, when an effective model seen in the last 30 days has no
  `[pricing]` entry. `recipe evaluate` prints a `caveat:` line, and adds a
  `model_caveats` JSON field, when the incumbent's and the candidate's
  runs used different models under one alias; it is a caveat, not a gate.
  A run's models are read over its whole tree (the root and every child
  run, the set `run_cost` sums). Ledger step v17 adds a nullable
  `trials.arm_run_id`, the run the arm itself executed as: `dataset replay`
  writes the replay run's id there, a live trial row its own run id. A
  trial row without one (every row written before v17) is not guessed at;
  the caveat block says `model caveats could not check N trial(s) recorded
  before arm runs were stored`.
- **`relais report --by recipe`.** Cost, acceptance and escalation per
  routing recipe revision, grouped by the recipe that routed each task's
  first worker dispatch (`<name>@<revision> [<12 chars of id>]`; a task
  routed with no recipe is named after how it was routed, one with nothing
  recorded is `unrecorded`). Replay and live trial-arm spend is printed on
  its own `trial spend:` line on every such render and is never part of an
  ordinary cohort. The figures are labelled observational — cohorts differ
  in which tasks they received, so they are not a comparison between
  recipes; `relais recipe evaluate` is. JSON gains `trial_spend` and
  `observational` (report schema version 8).
- **Live trials, OFF by default.** A machine can enable `[trials]` in
  `machine.toml` so `relais run` draws each eligible task's arm — the
  incumbent or one candidate recipe policy — with a recorded probability
  `1/(1+k)`, runs it, and settles the trial, so randomized evidence
  accrues from ordinary work inside hard daily caps (trial count and
  recorded spend, counted from the ledger; an unknown cost counts as the
  full ceiling). Machine-owned: a repository cannot enable it. Every
  candidate is admitted at run time through `validate_candidate` against
  the current policy and must hold its own trust grant; one that fails is
  dropped and named by `plan` and `run`. `plan` prints the assignment it
  would make and writes nothing; `run` writes one `trials` row at
  assignment (control included, `workspace_isolation = "live_worktree"`,
  with the arm list) and settles it once at the terminal state. New keys
  `seed`, `eligible_kinds` and `candidates`; `max_daily_trials` and
  `max_trial_cost_micros` now default to 0 (no trial). With no `[trials]`
  block, or `enabled = false`, nothing changes and no row is written.
  Ledger step v16 adds `trials.arms_json`. `relais doctor`'s `trials`
  line is now a status line, and `enabled = true` without a `seed` is a
  failure. See docs/SPEC.md §28 and docs/INTEGRATIONS.md.
- **`relais recipe evaluate` estimates live trials.** A candidate can now
  earn promotion from randomized evidence as well as from replays: live
  trials whose recorded arm list names the candidate (control rows
  included) are compared without pairing — Hajek inverse-propensity
  acceptance and cost per accepted change per arm, and an unpaired
  bootstrap interval seeded from the sorted trial ids. The randomized
  section has its own gates (20 observations per arm, no abstaining arm,
  minimum assignment probability above zero), is rendered as `basis:
  randomized, control n=…, candidate n=…`, and `ComparisonReport` gains
  an additive `randomized` field in place of `live_trials_set_aside`. See
  docs/SPEC.md §25 and §28.

## v0.6.0

### Upgrading

- **Re-run `relais install --claude`** (with `--user --write` if that is
  how it was installed): the `/relais` skill no longer tells callers to
  set `RELAIS_SESSION_ID` to the shell PID.
- **Add a `[pricing]` table to `~/.config/relais/machine.toml`** to price
  the orchestrating session's spend (see docs/INTEGRATIONS.md). Without
  it every orchestration figure is `unknown`, never zero. Prices are
  maintained by hand.
- **`relais run`'s stderr now begins with a `session:` line**; the
  outcome is the line after it. `relais plan`'s stdout is unchanged.
- The ledger migrates to schema v15 on first open (additive:
  `orchestration_usage`). An older binary cannot read it afterwards.
- **Consider denying `Agent` and `Task` to workers** in machine.toml
  `[permissions] disallowed_tools`: in print mode the Agent tool needs no
  permission, and a worker used it to hand its task to a subagent on a
  model of its choosing (#120, not yet fixed in the shipped floor).

### Added

- **`relais recipe promote <candidate.toml>` and `relais recipe
  rollback <name>`** (SPEC §27), the two human-gated ways a recipe
  revision enters or leaves `relais.toml`. `promote` admits the
  candidate through `validate_candidate`, recomputes the comparison
  from settled trials and proceeds only when every gate holds; a
  comparison below 20 paired tasks is refused with exit code 17 and
  nothing written. `rollback` appends a new revision repeating the one
  below the effective one, and needs no evaluation. Both print the
  fragment and the trust block for the resulting policy; `--write`
  appends the fragment as text, keeping every existing byte. Neither
  issues a grant: the next `relais plan` reports `missing_trust_grant`
  until a person pastes the printed block.

- **`relais feedback` gains `--note <text>`** (#98), recording free-text
  context on a final outcome the same way `relais decide --note`
  already does. `relais explain <run>` prints that run's own outcome,
  with the note when one was given. Omitting `--note` stores no note
  and adds no suffix to the outcome line.
- **`relais usage import` and `relais report` now account for the
  orchestrating Claude Code session's own spend, not just workers'.**
  Cost per accepted change used to leave out the session that wrote
  contracts, reviewed candidates and landed PRs — measured on one
  machine as the largest line: about $44 of worker/review/repair spend
  in the ledger against roughly $290 the orchestrating session itself
  spent, moving `relais report`'s printed $8/accepted-change to the real
  $31. `relais usage import [--session <id>] [--projects-dir <path>]`
  reads a session's Claude Code transcript (`~/.claude/projects` by
  default, honouring `CLAUDE_CONFIG_DIR`) and every subagent file beside
  it, prices it from a new `[pricing]` table in
  `~/.config/relais/machine.toml` (never from constants in the code),
  and records it in a new ledger table keyed by the transcript's own
  `message.id` — idempotent, so importing the same session twice
  inserts nothing the second time; of a message's streamed lines the one
  with the most output is kept, and a message imported mid-stream grows
  to its final count on the next import. The figure is labelled
  `estimated` (tokens × price table), never `actual`. Only a session that is the
  `root_session` of at least one run is imported; a worker's own session
  never is, since it is already paid for as a usage event of its run. A
  session predating the session-identity fix (#119, `root_session` a
  bare shell PID) is reported `unattributable`, counted, never guessed
  at; one whose transcript cannot be found is `transcript missing`.
  `relais report` imports before rendering unless `--no-import` is
  given, and now prints orchestration spend beside worker spend on every
  render, plus cost-per-accepted-task both without and with
  orchestration folded in — the latter labelled an upper bound, since
  one orchestrating session can do work unrelated to relais runs too.
  Orchestration spend is never netted against worker spend, hidden
  behind a flag, or folded silently into the worker figure. See [docs
  /INTEGRATIONS.md](docs/INTEGRATIONS.md#orchestration-usage-import) and
  [SPEC §11](docs/SPEC.md#11-cost-and-resource-accounting).

- **`relais recipe list`, `relais recipe show <name>` and `relais recipe
  diff <candidate.toml>` let a person see what a policy declares before
  anything is replayed or evaluated.** All three are read-only. `list`
  prints every recipe the repository's `relais.toml` declares — name,
  revision, enabled, tier, kind, scope and `recipe_id` — one per line,
  saying so in words when there are none rather than printing nothing.
  `show` prints every revision of one recipe, including its `models`,
  `execution`, `context` and `review` blocks when set, each still marked
  DECLARED AND HASHED, NOT YET READ by routing (`models` is read from
  v0.8.0 on and no longer carries the mark); an unknown name is
  refused, naming the recipes that do exist. `diff` compares a
  candidate's recipes to the repository's own field by field, using each
  side's EFFECTIVE value rather than its compact form, so a field a
  candidate leaves at its default never prints as an absent `null` —
  derived from each recipe's own shape, not a hand-picked list, so a
  field added to `RecipeSpec` later shows up without anyone remembering
  to add it — and states whether `route::validate_candidate` would admit
  the candidate,
  quoting the rejection when it would not. Admissible is not approved:
  an admitted candidate still needs its own trust grant, and none of the
  three commands grants, replays, evaluates or writes anything.

- **`relais recipe evaluate <candidate.toml>` turns replayed arms into a
  comparison that says what it is.** It reads every settled trial in the
  ledger whose arm ran under one of the candidate's own recipes, pairs
  each task's arm against the incumbent result the task's source run
  already earned — one paired observation per task, so a task replayed
  twice does not outweigh one replayed once — and reports per-arm
  acceptance, cost per accepted change, and a paired bootstrap interval
  over the candidate-minus-incumbent acceptance difference. The bootstrap
  is seeded from a deterministic hash of the paired task ids alone, so
  the same trials give the same interval on any machine, in any order.

  **The verdict is unspellable unless every gate passes.** Following
  `route::CandidateRecipe`'s own pattern, `Promotable` has a private
  field and no public constructor: only `ComparisonReport::promotable`
  mints one, and only when `ComparisonReport::failures` — recomputed from
  the report's own stored figures on every call, never a cached boolean —
  comes back empty. A report whose figures are edited after the fact
  disagrees with its own prior verdict instead of asserting one; a test
  proves it by editing a passing fixture's `paired_tasks` down and
  watching the recomputed failures change underneath it.

  `ComparisonBasis` distinguishes what a comparison rests on: `Replay`
  (what `relais dataset replay` produces today), `Randomized` (nothing
  produces this yet), and `Observational`. An observational basis fails
  its own named gate and can never promote, whatever the numbers say —
  it was never assigned, so it is not a comparison. The gates also
  require at least 20 paired tasks and refuse when an arm's off-policy
  acceptance estimate has no support: zero trials, or an assignment
  probability that is zero or non-finite abstain explicitly rather than
  guessing a number. Cost follows `TrialCost`: a trial whose usage was
  never reported does not enter a mean as zero, and the report counts how
  many accepted arms had unknown cost rather than dropping them silently.

  **The first intended real use is a three-task proof of mechanism, and
  it cannot promote.** With 20 paired tasks required and three replayed,
  the command refuses, states its basis and count together
  (`basis: replay, n=3`), and names the unmet gate in words. A test
  asserts the rendered output contains no sentence — no "PASSED", no
  approval — a reader could quote as promoting the candidate.

  **Nothing here promotes, writes a policy, or issues a grant.** The
  command reads settled trials and reports; the printed output says so in
  its first two lines, and `relais promote` — which activates a learned
  artifact, not a recipe — remains the only thing in this crate that
  activates anything.

- **A controlled comparison now has somewhere to live.** Ledger
  migration **v14** (`LEDGER_SCHEMA_VERSION` 13 → 14) adds a `trials`
  table, a nullable `runs.purpose` and a nullable `dispatches.trial_id`.
  A `trials` row records ONE ARM of one comparison: which task and
  source run it derives from, the incumbent and arm recipe ids, the
  arm's index and the assignment probability it was drawn with, the
  seed, the base sha, the contract hash, the verification profile hash,
  how the workspace was isolated, and — once settled — the outcome
  (`accepted`, `rejected` or `errored`), whether it was accepted without
  escalation, its cost, its cost completeness and its duration. Cost is
  nullable and `NULL` means unknown, never zero: a trial whose usage was
  never reported does not read as free. A `settled_at` records when the
  arm concluded, which `created_at` cannot — without it an arm that never
  settled and one that settled instantly are the same row.

  The figure and its completeness are ONE value, `TrialCost`, because as
  two arguments they could disagree: a zero marked `unknown` made a trial
  whose usage was never reported read as FREE, and a missing cost marked
  `actual` named a figure that was not there. `TrialCost::new` refuses
  both, the reader pairs stored columns through it, and a row already
  holding a disagreeing pair is `Corrupt` rather than free. The ledger
  already enforced this for usage rows in migration v2 with
  `CASE WHEN completeness = '"unknown"' THEN NULL ELSE cost_micros END`;
  the rule now lives in the type instead of being restated in SQL.

  Settling is once. `settle_trial` matches `outcome IS NULL` and requires
  exactly one affected row, so an unknown trial id and an
  already-settled arm are both errors rather than a silent `Ok(())` — a
  settlement lost to a typo, or a first outcome quietly replaced by a
  second, are the two ways this row stops being the one record of what
  happened to the arm. An `arm_index` that cannot be one is `Corrupt`
  rather than wrapped: `as u32` read a stored `-1` back as `4294967295`.

  **Nothing yet assigns a trial.** No routing decision consults the
  table, no code path gives a run a purpose, and no dispatch is given a
  trial id — this release is storage and readers only, so a reader should
  not conclude trials are running. What keeps a model out of a comparison
  is not the visibility of the writers but that no CLI flag and no
  `TaskContract` field names a trial's arm or the probability it was drawn
  with; a worker is a separate process and cannot call a Rust function at
  any visibility. A test over the CLI and contract sources asserts that,
  and it must keep holding when assignment is written.

  `runs.purpose` (`RunPurpose`: `replay` or `trial_arm`) is a typed
  value with an exhaustive parse, not a free string. `NULL` means an
  ordinary run — every run that already exists, and the overwhelming
  majority of runs going forward — and is never confused with a
  recorded purpose. `Ledger::trials_by_task`, `Ledger::trials_by_run`
  and `Ledger::run_purpose` are typed readers: a stored row with an
  unrecognised outcome, cost completeness or purpose comes back as
  `LedgerError::Corrupt`, never silently normalised into a default.

  The migration is purely additive: a ledger frozen at exactly v13
  upgrades without losing or rewriting any existing row, and every run
  and dispatch written before it reads back as ordinary work with no
  trial id. **Nothing here assigns a trial.** No routing decision
  consults the `trials` table, no run is given a purpose by any existing
  code path, and no dispatch is given a trial id — this package is
  storage and readers only, called nowhere outside test code; assignment
  is a later package. The table is not written by anything a worker or
  a model controls: no contract, prompt or worker output can name a
  trial id, an arm index or an assignment probability.

- **A run's receipt and dispatch intent now name the recipe that covered
  the task.** `Receipt` gains `recipe: RecipeRecord` and
  `verification_profile_hash`, and `record_dispatch_intent` records the
  same recipe id, name and revision beside the model, effort, harness,
  tier and kind it already carried.

  `RecipeRecord` has three states rather than two, because an `Option`
  cannot hold the difference and the difference is load-bearing:
  `NotRecorded` for a receipt written before the field existed, which
  said nothing either way; `NoneCovered` for a run whose route is known
  and which no configured recipe covered; and `Covered` naming the
  recipe. Collapsing the first two into one `None` would let a reader
  counting runs a recipe produced score the receipts already on disk as
  "no recipe covered" — a positive claim about a fact they never
  recorded.

  `verification_profile_hash` hashes the verification PROFILE that
  actually judged the candidate — its setup, commands, amont checks and
  waivers, inputs and cache setting — not `policy_hash`, which moves
  whenever anything in the policy moves, including a recipe promotion
  that touches no check, and so cannot answer "was this judged by the
  same checks".

  Both fields are `#[serde(default)]`, following the `criteria` field's
  precedent. `Receipt::hash()` is computed once at store time and nothing
  ever recomputes it to compare, so a receipt written after this change
  hashes differently from one written before: it records more, which is
  the point and not something to "stabilize" with `skip_serializing_if`.

  A test parses the receipts actually stored on this machine rather than
  a fixture of the right shape — and found that two of the five have
  never been readable, for a reason predating this change:
  `CheckOutcome::ended` was added without a serde default, so every
  receipt written before `bbc0589` (#24) fails with ``missing field
  `ended` ``. That is filed as #108 and is NOT fixed here; the honest fix
  needs an `Ended` variant meaning "the record does not say", which is a
  design decision of its own. The test asserts those two still fail for
  exactly that reason, so fixing #108 breaks it deliberately.

- **A dispatch now records which routing strategy actually decided its
  route.** `RoutedBy` (`DeterministicRecipe`, `RiskFloor`,
  `LearnedArtifact` or `ConservativeBaseline`) gains a stable string form
  and `Serialize`/`Deserialize`, and `record_dispatch_intent` stores it
  against every dispatch. Ledger migration **v13** adds a nullable
  `dispatches.routed_by` column — additive, like every migration before
  it: no existing row is rewritten. A dispatch recorded before v13 reads
  the column back as absent, never as `ConservativeBaseline` — "nobody
  recorded how this was routed" and "the router ran and abstained to the
  baseline" are different facts, and a pre-v13 row only ever carries the
  first one. `learn::dataset` now reports a per-route breakdown of its
  records, excluding — and counting, with a reason — any record whose
  dispatch has no recorded route.

- **The learner is now keyed on the recipe that produced a run, not just
  its model profile.** `ProfileIdentity` becomes `RecipeIdentity` and
  gains `recipe_id`: the identity of the deterministic recipe that
  covered the task (`RecipeSpec::recipe_id`), alongside the
  model/effort/harness it already carried. Two runs that differ only in
  the recipe revision that produced them are now two different
  identities; two runs under a byte-identical recipe (or with no
  covering recipe at all) are one. `predict` abstains — never guesses —
  when asked about a `RecipeIdentity` the active artifact has not
  observed, exactly as it already did for an unseen model or harness.

  `FEATURE_SCHEMA_VERSION` moves `1` → `2`, `DATASET_VERSION` `3` → `4`,
  `ARTIFACT_SCHEMA_VERSION` `4` → `5` and `EVAL_SCHEMA_VERSION` `2` → `3`
  together: an artifact, the dataset it was trained on and the features
  that describe it are one fact recorded in four places, and a version
  that moved alone would let a reader pair a new artifact with an old
  dataset. **Existing learned artifacts and datasets must be rebuilt** —
  `relais dataset build` and `relais train` again — nothing on this
  machine silently reads an artifact or dataset written under the
  previous versions; a stored artifact at an older schema version is
  refused outright, naming the version found and the version expected.

- **A recipe is now a versioned, hashed unit.** `[[recipes]]` entries in
  `relais.toml` gain `revision` (`u32`, default `0`) and `enabled`
  (`bool`, default `true`), plus optional per-recipe `models`,
  `execution` and `context` blocks — **declared and hashed, and not yet
  applied to anything.** Nothing reads them: `route` still takes a
  recipe's `tier` and no dispatch path consults its models or execution.
  Setting one today therefore changes the authority hash — and so costs a
  trust re-grant — while changing nothing that runs. They are here so the
  shape and the hash settle in one release rather than two; the release
  that reads them will say so. Each recipe now carries a `recipe_id`, a
  pure content-derived
  identity (everything about the recipe except its `name`) that is
  stable across runs and process restarts. When several recipes cover a
  task, `route` selects the highest `revision` among those that are
  `enabled` — a disabled recipe is never selected even at the highest
  revision, and a recipe that does not cover the task is never selected
  whatever its revision. `relais.toml` now refuses two recipes sharing
  `(name, revision)`, and refuses two recipes sharing a `recipe_id` (the
  same executable content declared twice), each with a typed error
  naming the offenders.

  `POLICY_SCHEMA_VERSION` becomes `2`; `relais.toml` at `schema_version =
  1` still validates unchanged, and `schema_version` itself stays outside
  the authority hash as it always has.

  **A repository with recipes shaped as they are today does not need to
  re-issue its trust grant.** Every new `RecipeSpec` field is
  `skip_serializing_if`-omitted when it carries its default, so a recipe
  written before this change — no `revision`, no `enabled`, no
  `models`/`execution`/`context` — serializes exactly as it did, and the
  authority hash it feeds does not move. A repository that starts using
  `revision`, `enabled: false`, or a per-recipe override for the first
  time changes what the recipe actually authorizes, and its trust grant
  is invalidated the same way any other declaration change invalidates
  one — that is not new here, it is the existing rule applying to a
  field that is new.

- **Depth is now enforced on the hook path, where a caller resolves.**
  As of Claude Code 2.1.283, a nested spawn's own `PreToolUse` — one made
  from inside a subagent — carries `agent_id`, naming the agent that made
  it (`crates/relais/tests/fixtures/hooks/README.md`). `DispatchRequest`
  gains `caller_agent_id`, carrying that agent id on the wire, and the
  coordinator (`AdmissionState::resolve_caller`) resolves it into the
  dispatch that agent is bound to and enforces `max_agent_depth` against
  it through the existing depth check — the same one a managed
  dispatch's own `parent_dispatch` already goes through, not a second
  one. A top-level spawn names no caller and is never given a fabricated
  one, so it still enforces no depth beyond its self-report of 0; a
  caller this coordinator holds no binding for — never bound, or its
  lease already lapsed — resolves to no parent the same way and is
  admitted rather than refused for it, since that is missing knowledge,
  not a violation. `relais coordinator status` and `relais report`'s
  enforcement line say so plainly now, instead of claiming depth is
  unenforced on this path outright.

  `caller_agent_id` is additive and `#[serde(default)]`, not a
  `PROTOCOL_VERSION` bump: an older relais's request has no such key and
  deserializes with `None`, and a newer request's extra key is simply
  unread by an older daemon that predates the field, since neither
  `DispatchRequest` nor the `Request` wire enum denies unknown fields
  inside an embedded struct. Both directions of that mixed-version pair
  are exercised with no live daemon of either version. **Upgrading past
  this change needs no `relais coordinator stop`.**

  Still not enforced on this path: money. The run a hook registers
  carries no budget, and nothing here changes that.

- **The hook compatibility record now names what the harness can DO, not
  only which fields fired.** `relais doctor --probe-hooks`'s `CompatRecord`
  gains a `capabilities` section — `agent_tool_name` (whether the harness
  sends `Agent` or `Task`), `parent_agent_id` (whether a nested spawn made
  from inside a subagent carries its own `agent_id`, joining parentage at
  depth two), and `post_tool_use_failure_fires` — each derived from the
  recorded payloads by a pure function, never hardcoded. A capability the
  recordings cannot settle reads as `unknown`, never as `false`: a probe
  that failed to exercise a case must never be reported as the harness
  lacking it. The probe prompt now forces a subagent to itself launch a
  second subagent, so the nested-spawn case is actually measured rather
  than assumed; `relais doctor` reports the capabilities alongside the
  existing freshness finding, and a pre-existing record without them is
  reported as absent, not as every capability being false.

  Nesting is read from what a payload SAYS, never from where it sits in
  the sequence. Because `agent_id` is absent at the top level and names
  the caller otherwise, a spawn that CARRIES one was made from inside a
  subagent and proves the case; a spawn without one cannot be told apart
  from a top-level spawn and proves nothing. `parent_agent_id` is
  therefore `Known(true)` or `Unknown` and never `Known(false)`, which a
  test asserts over every shape of input: claiming the harness omits the
  caller would need evidence no single payload carries. Likewise
  `post_tool_use_failure_fires` is only `false` once the deliberately
  failing read was itself recorded — a session whose model skipped that
  step measures the prompt, not the harness. The path that read uses is
  one constant the prompt and the derivation share, with a test that the
  prompt still names it, so a rename cannot quietly turn the capability
  into a permanent `unknown`.

- **The boundary a learner may not cross now has a name:
  `route::validate_candidate(incumbent, candidate, bounds)`.** It is the
  ONLY way to obtain a `CandidateRecipe` — the type's fields are private,
  and nothing else constructs, derives `Default` for, deserializes, or
  converts into one. The check is DEFAULT-FIXED, not default-tunable: a
  candidate `RepoPolicy` may differ from the incumbent only in `recipes`,
  and every other field — `schema_version`, `models`, `execution`,
  `context`, `integrations`, `verification`, `risk`, `architecture` — must
  serialize byte-identically, enforced by an exhaustive struct
  destructure so a field added to `RepoPolicy` later fails this function
  to compile rather than silently becoming tunable. Recipe history is
  append-only: a candidate's `recipes` must start with every recipe the
  incumbent already declared, in that order, and an appended entry may
  retune only `tier`, `enabled`, `models`, `execution`, `context` and a
  new per-recipe `review` — never `name`, `kind` or `scope_within`.

  `RecipeSpec::review` is **declared and hashed, not yet read**, like the
  `models`, `execution` and `context` blocks beside it: nothing resolves a
  recipe's review level today, so setting one costs a trust re-grant and
  changes nothing that runs. It is bounded here anyway, because the
  validator has to refuse a lowering BEFORE the field is read — otherwise
  the first release that reads it inherits candidates already accepted
  with review lowered. An absent review resolves through
  `Review::default()`, which is `Optional` and not `Off`, so
  `None → Some(Off)` is a lowering and is refused.

  Tuning is bounded by a caller-supplied `TuningBounds` (an allowed model
  set, allowed efforts, numeric knob caps and whether nested agents may be
  granted at all), a `revision` that strictly advances past its
  family's highest, and a tier that never falls below the floor
  RE-DERIVED at validation time from the candidate's own risk rules and
  the task kind, using the exact `route::kind_floor` and the same
  risk-floor logic a real task's floor is computed with — never read from
  a field the candidate supplies, never a second copy of the rule. Two
  property tests back this: one asserts every accepted candidate's risk,
  verification, architecture and integrations are untouched and every
  recipe clears its floor; the other states the adversarial case
  directly — no generated candidate that lowers a tier below its floor,
  weakens verification, or edits risk rules can ever come back `Ok`.

  Two things a candidate may not touch at all, distinct from a knob above
  its cap because no value makes them admissible: `allow_nested_agents`,
  which is a capability rather than a number — before the sub-structs were
  destructured field by field, a candidate revision setting it to `true`
  was ACCEPTED, so a learner could have turned on nested agent spawning —
  and `effort`, which is spend a learner does not raise for itself.

  `CandidateRecipe` lives with `validate_candidate` in a private module
  with a private field, so nothing else can mint one: a forged
  `fn forged(p) -> CandidateRecipe { CandidateRecipe { policy: p } }`
  elsewhere in the file is `error[E0451]: field `policy` ... is private`.
  A source scan was tried first and let that exact forgery through, since
  it exempted the whole file — and a grep cannot tell a construction from
  a `matches!` pattern anyway.

  NOTHING IN THIS PACKAGE PROMOTES ANYTHING. `validate_candidate` decides
  admissibility and returns a value; no policy file is written, no trust
  grant is issued, no recipe is enabled, and no learner calls it yet.

- **`relais dataset replay` re-runs a task's already-accepted run under a
  candidate recipe.** `relais dataset replay --task <id> --recipe
  <candidate.toml> [--dry-run]` admits the candidate through
  `route::validate_candidate` (the same door a learner's own proposal
  goes through — a candidate it refuses is refused here with that same
  rejection), refuses a source run that is not `Accepted`, and refuses
  when the verification profile that would judge the replay differs from
  the one recorded on the source run's receipt.

  **THE REPLAY WORKSPACE DOES NOT CONTAIN THE ACCEPTED ANSWER.** It is
  built as a fresh, single-commit checkout at the source run's base SHA —
  `git init` plus a shallow `git fetch` of exactly that commit — never a
  `git worktree add` of the live repository, whose object store would
  make the accepted candidate's own later commit one `git show` away.
  `workspace::create_replay_checkout` is the boundary; a new test asserts
  the accepted candidate's own commit is unreachable as a git object in
  the replay checkout, not merely absent from a working tree.

  **This costs real money, per task replayed, and compares nothing on
  its own.** A replay dispatches a real worker through the same
  `runner::execute` path `relais run` takes, so its usage is ordinary
  `CostKind::ApiSpend` under the same admission gate and per-run
  ceilings — there is no separate cost kind or bypass for it. It records
  exactly one `trials` row: `assignment_probability = 1.0` (nothing was
  sampled), `workspace_isolation = "fresh_checkout_no_accepted_answer"`,
  settled once through the existing `Ledger::settle_trial`, under a run
  carrying `RunPurpose::Replay`. `--dry-run` reports what would run — the
  source run, the candidate's covering recipe, the verification profile
  hash checked — and spends nothing: no worker, no trial row, no usage.

  NOTHING HERE PROMOTES OR COMPARES ANYTHING. A replay produces one arm's
  result for one task; it does not evaluate, score, rank or promote a
  recipe, and a single replay — or a small, deliberately-run set of them
  — is not evidence that one should be. The command's own output says so
  on every run, dry or not.

  **A candidate needs its own trust grant before it can be replayed.** A
  replay runs under the candidate's policy, so its authority hash is the
  candidate's, and `grant_key(authority_hash, repo_identity)` will not
  match the incumbent's grant — the first replay of a candidate stops at
  the ordinary missing-grant refusal and prints the block to paste. That
  is the design, not an obstacle to route around: `validate_candidate`
  decides what is ADMISSIBLE mechanically, and a trust grant is the
  person saying they reviewed this particular candidate. Replay spends
  real money dispatching workers, so it is not a door that opens without
  review.

  The replay checkout inherits the source repository's `origin`, so it
  carries the same repository identity the task's own runs do — without
  that, a bare `git init` gave every replay a fresh identity derived from
  a throwaway path, no grant could ever match it, and every replay would
  have blocked at preflight before dispatching anything. A source
  repository that names no `origin` is refused rather than given an
  identity that is a temporary directory.

### Fixed

- **`relais feedback --task <id>` now finds a task's accepted run when
  the acceptance was a person's salvage (#118).** It used to search only
  for a run the runner itself accepted, so a task whose only acceptance
  was `relais decide --answer salvaged` refused with `task … has no
  accepted run on record` even though `relais feedback <run-id>` would
  accept that exact run directly. Both paths now share one definition of
  "accepted" — an exhaustive match over the run state — so they cannot
  drift apart again; `relais report`'s accepted/standing task counts
  already used the wider definition and are unaffected.

- **A replay checkout's working tree is no longer empty (#126).**
  `workspace::create_replay_checkout` fetched the base commit but never
  checked it out, so a caller reading the tree before dispatching — such
  as preflight resolving architecture decisions from a tracked
  `.adr.yaml` — found nothing, and every replay in a repository requiring
  that decision blocked at preflight before spending anything. It now
  checks out `FETCH_HEAD` detached after the fetch, so the checkout's
  working tree is actually the source repository's tree at the base SHA.

- **`recipe evaluate` no longer scores an errored trial as a rejection
  (#125).** A task's earliest settled trial could be one that errored on
  an infrastructure fault rather than a verification verdict —
  `TrialOutcome::Errored`'s own doc already says it is "not comparable
  evidence for or against the arm" — but `evaluate_candidate` paired on
  whichever trial settled first regardless of outcome, so an errored
  trial that happened to be earliest became that task's only observation
  and read as a rejected arm. Each task now pairs on its earliest settled
  NON-errored trial; a task with only errored trials contributes no pair.
  Errored trials are set aside, not dropped: the report counts how many
  it excluded for the candidate and prints that count in its rendered
  output (and its JSON, additively).

- **`relais plan` now refuses a contract whose read hints do not resolve
  at the base revision, exactly as `relais run` already does (#97).**
  `plan` used to route a contract whose `read_hints` named a path the
  base revision does not have, printing a route a subsequent `run` would
  then block on preflight — the fingerprint check `run` performs in
  `assemble_context` now also runs in `plan`, before it prints a route,
  and reports `read_hint_unresolvable` naming each unresolvable hint and
  the base revision.

- **A CLI call now attributes to the actual Claude Code session, not the
  shell PID.** `resolve_session_id` read `CLAUDE_SESSION_ID`, a variable
  no installed Claude Code sets; it never fired, so every run fell
  through to the parent-PID fallback and `root_session` on every ledger
  row was a shell PID — per-tab attribution had silently become
  per-shell. It now reads `CLAUDE_CODE_SESSION_ID`, the variable Claude
  Code 2.1.283 actually exports to its Bash tool (measured against the
  same session's own hook journal). `RELAIS_SESSION_ID` still overrides
  it explicitly when set. The resolution now reports which of the three
  happened — override, Claude Code session, or PID fallback — as a typed
  value, and `relais run`, `relais plan` and `relais dataset replay`
  print it on stderr before anything executes; a fallback also prints a
  warning naming why. **A `run`'s stderr now begins with this `session:`
  line; the outcome (`accepted:`, `interrupted:`, …) is the line after
  it** — a caller that read the outcome from stderr's first line must
  skip it. `plan`'s stdout is unchanged. The `/relais` skill `relais install --claude`
  writes no longer tells callers to compute
  `RELAIS_SESSION_ID="${CLAUDE_SESSION_ID:-$$}"` themselves — that
  construction always produced the PID, since the variable it read never
  existed — and instead lets `relais run` derive the session on its own.
  **Existing installs must re-run `relais install --claude` to replace
  the skill text.** Runs already recorded in the ledger keep the PID they
  were attributed under; that mapping is not backfilled, and attribution
  is correct from this release forward only.

## v0.5.0

### Added

- **`relais install --claude` now ships two more skills relais owns end
  to end, and `/relais` states its own inputs and completion criteria.**
  `/relais-verified-push` walks the four steps that make a `git push`
  trustworthy — `amont list --json --stage pre-push --pushed`, `amont
  rehearse --wait`, a bare `git push`, then `git ls-remote origin
  refs/heads/<branch>` to confirm the ref moved — and says why the push
  itself must never be piped into `tail`/`head`/`grep` (a pipeline's
  exit status is the last command's, not the push's). `/relais-architecture-conflict`
  states aval's exit-code contract for `aval resolve <key> --json` (0
  active, 4 undecided, 5 contradiction, 6 retired, 7 unknown, 1/2/3 tool,
  usage or corpus failure) and, on a contradiction, hands back a
  decision naming both readings rather than picking one. `/relais`
  itself gained an `## Inputs` section naming what the caller must
  supply before a contract can be written, and a `## Done when` section
  of checkable completion criteria.

  A test asserts the verified-push body names all four steps and that no
  line of it pipes a mutating command into `tail`, `head` or `grep`, so
  the skill cannot come to teach the failure mode it exists to prevent.
  The test carries no exemption for prose: an earlier version skipped any
  line containing `…` or "Do not", and that exemption was measured to let
  `git push origin … | tail -1` sit inside the fenced step a reader
  copies from and still pass. The body is instead worded so the warning
  names `git push` and the trimming commands in separate code spans,
  leaving every line that carries both a genuine invocation.

  `docs/SPEC.md` §3 and `install`'s own module doc said `--claude` writes
  "a `/relais` skill"; both now say skills, so no copy of that fact
  disagrees with `owned_files()`.

- **A hook refusal now carries the rule that produced it, the reason, the
  remedy and whether relais decided or could not tell, as separate fields
  rather than one opaque sentence.** `hook::decide::Refusal` replaces
  `HookAnswer::Refuse`'s bare `reason: String` with a `rule: RefusalRule`
  (spanning both the hook's own rules — a queue timeout, a coordinator
  that could not be reached — and admission's own `Refusal` codes), a
  `reason`, a `remedy`, and an `availability: Availability` distinguishing
  `Decided` from `Unknown`. `Refusal::sentence()` renders the exact text a
  person and the model already saw, built from those fields rather than
  stored beside them, and the hook journal now records `rule` and
  `availability` alongside `reason`, so `relais doctor` and a person can
  group firings by which rule fired and tell a session that hit its limit
  from a machine whose coordinator was unreachable.

- **A pre-authorized model substitution is accepted and recorded instead
  of ending the run, and a person can salvage the work of one that still
  ends anyway (#49).** `[routing].approved_substitutions` in
  `machine.toml` names exact `requested`/`effective` model pairs a person
  reviewed in advance; a dispatch that matches one is
  `ModelVerification::Approved`, a new outcome distinct from both a plain
  match and an unapproved `Substituted` — dispatch carries on, and the
  usage event already recorded both identities, so the money is
  attributed to the model that actually ran and the route's own request
  is not lost. The list is machine-owned, like `allowed_models`: a
  repository cannot widen what it spends by naming its own approvals.
  Separately, a terminal run relais itself never accepted — one that
  failed, was blocked, or ran out of budget, for a reason that may have
  nothing to do with the work itself — can now say a person finished and
  merged its candidate anyway: `relais decide --answer salvaged
  --candidate <sha>` moves the run to a new `accepted_by_person` state,
  keeps the reason it originally ended (never overwritten by the
  salvage's own `decision_salvaged` resolution), and `relais feedback`
  now accepts it, checking `--candidate` against the one the salvage
  recorded rather than the discarded attempt. The primary "cost per
  accepted change" metric now counts a salvaged run as accepted, closing
  the gap where relais's own spend on a run a person rescued vanished
  from the denominator.

- **A run still waiting on a person can be salvaged too, not only a
  terminal one (#86).** `relais decide --answer salvaged --candidate
  <sha>` used to refuse outright whenever a run already carried a
  decision row of its own — which conflated a run a person had already
  answered (rightly refused, a second answer) with a run merely waiting
  on one (wrongly refused: the row is open, nobody has answered it yet).
  `record_salvage` now tells the two apart: an OPEN row is resolved by
  the salvage itself, in place of the answer that never came, while a
  RESOLVED row still refuses a second answer exactly as before. Either
  way the run's own reason for stopping is kept, never overwritten by the
  salvage's own resolution, and no decision already recorded is
  rewritten. `salvaged` is a person's acceptance of specific work — the
  candidate it names — distinct from `decided`, which resolves a question
  and says nothing about whether code shipped; its help text, SPEC §9 and
  SPEC §11 say so now. A release scenario drives the loop the issue
  measured: a run that stopped `needs_decision` is salvaged, `report`
  counts its task as accepted by a person with its cost attached, and
  `feedback` then attaches a correction magnitude to it.

- **A queued spawn now waits for a seat instead of being refused at
  once.** Measured on Claude Code 2.1.282: a `PreToolUse` hook holds its
  tool call open for as long as it runs, so relais no longer has to
  refuse a spawn the moment it queues — the refusal that used to say "a
  hook cannot hold a tool call open" was false. `queue_wait_secs` under
  `[admission]` in machine.toml (default: 2 seconds) names how long a
  queued spawn polls for a freed seat before giving up; zero keeps
  today's immediate refusal. The polling re-asks the coordinator's
  existing admission protocol at `runner::ADMISSION_POLL`'s cadence — the
  same one `relais run` already uses — so no new coordinator request or
  wire message was needed. The `PreToolUse` handler timeout `relais
  install --claude --hooks` writes is now derived from the wait (plus
  the coordinator's own connect and round-trip timeouts, plus a margin)
  rather than left absent — an absent `timeout` field waits
  indefinitely, measured at 300 seconds with nothing suggesting a
  ceiling — and every other installed handler now carries an explicit,
  modest one too. `relais doctor` fails (not warns) when a recorded
  settings.json timeout no longer covers the configured wait, since the
  hook cannot read its own handler timeout and a stale one silently
  turns every capped spawn into an admission nobody decided. A hook
  killed mid-wait cannot strand the seat it was waiting on: an admitted
  but never-claimed dispatch is now reaped on its own short grace
  (`admission::UNCLAIMED_GRACE`, 5 seconds) rather than a lease's
  300-second one. The hook journal now records `waited_ms` and an
  `outcome` (`immediate`, `admitted_after_waiting`, or
  `refused_after_waiting`) for every firing.

- **`relais coordinator status` and `relais report` now derive their
  enforcement line from the coordinator's own counts instead of printing
  a fixed sentence nothing computed.** Every `DispatchRequest` now names
  a `DispatchSource` (`ManagedRun`, `HookAdmitted`, or `Observed`, the
  caller's own label, defaulted to `ManagedRun` for anything
  deserialized without one); `StatusSnapshot` carries live and admitted
  counts by source plus expired-but-unreaped hook leases; and
  `Enforcement` gains `Observed` for the honest case where nothing is
  capping a session at all. The rendered line names both halves of the
  hook-admitted path: what IS capped (agent count per session and per
  run) and what is NOT (depth — a hook payload joins no spawn to its
  parent — and spend — the run a hook registers carries no budget).
  `relais report`'s JSON carries the same summary under a new
  `enforcement` key (`REPORT_SCHEMA_VERSION` 5 → 6).

### Docs

- **The Claude Code hook integration now has its own document,
  `docs/INTEGRATIONS.md`.** The README's `Known limits` section had grown
  four hook-specific bullets one measurement at a time; they moved there
  along with what `relais install --claude --hooks` actually wires (the
  seven targets, the timeouts and where each number comes from, how to
  remove it) and what `relais doctor` reports on it, each keeping the
  measurement that established it. The README keeps the limits that are
  not about hooks and points across for the rest.

### Changed

- **BREAKING: the coordinator wire protocol is now 3
  (`PROTOCOL_VERSION` 2 → 3).** Two requests were added —
  `BindAgentLease` and `SettleByAgent` — and a coordinator left running
  from an older install does not have them. Run `relais coordinator
  stop` before upgrading (or after: the first command against a v2
  daemon names the skew and says the same thing), and the next command
  starts a coordinator that matches.

### Fixed

- **`doctor` and `install --hooks` now see every settings file Claude
  Code merges, not just the first that matches (#94).** Measured on
  2.1.282: a relais command wired into `.claude/settings.local.json`
  fires alongside one in `.claude/settings.json`, both on `PreToolUse`,
  on every spawn. `hook-live` and `hook-timeout` used to `find_map` over
  the project's `settings.json` then the user's, so a hook wired only in
  the local file was reported as absent — and following doctor's own
  advice to install one is how a machine ends up with two. Both findings
  now read `install::settings::settings_candidates` (the project's
  `settings.json`, its `settings.local.json`, then the user's
  `settings.json`) and treat a command recorded in more than one of them
  as a failure of its own, naming every file it is in, rather than
  silently checking whichever one they saw first. `relais install
  --claude --hooks` reads the same list before writing: if a relais
  command is already recorded in one of the OTHER files, it refuses and
  writes nothing rather than adding the very duplicate this issue is
  about. `docs/INTEGRATIONS.md`'s troubleshooting entry no longer tells a
  reader to work around the blind spot by hand — there is nothing left to
  work around.

  Two narrower blind spots in the same scan went with it. The candidate
  list is now built from the directory the command was invoked in and the
  home directory, passed in as `MergedRoots`, rather than derived from
  whichever directory the install is writing to: for a `--user` install
  the target's own parent IS the home scope, so deriving the project root
  from it pointed at `~`, and a user-scope install never looked at the
  project's files at all. And a candidate that exists but cannot be
  opened is no longer read as absent: `install` refuses rather than write
  a possible duplicate it could not rule out, and every doctor finding
  that reports "nothing is wired" names the files it could not read in
  the same breath — an absence concluded over a file nobody could open is
  not an absence.

- **A baseline check the wall clock or a signal cut off is
  `BaselineUnrunnable`, not a baseline failure.** The base's preflight
  filtered baseline checks for exit-127 "command not found" only, so a
  check that timed out, was cancelled, or died on a signal fell through
  to the ordinary failure count — reported as `needs_decision
  (baseline_failure_not_waived)` alongside a base the checks actually
  passed on, pointing a reader at "these checks also fail at the base"
  when the base gave no verdict at all. The baseline preflight in
  `runner/mod.rs` now also treats `Ended::TimedOut`, `Ended::Cancelled`
  and `Ended::Signalled` as no-verdict endings, and the block's detail
  names the check, how it ended (`Ended::describe`) and the wall limit
  it ran against, so a reader is pointed at contention or at a limit
  that is too low instead of at broken code. `verify::unrunnable` keeps
  meaning "command not found" for every caller that asks about a
  candidate — a candidate check that times out is still, correctly, a
  failure; only the base's own preflight makes this wider judgement.

- **A coordinator restart keeps the facts its caps depend on.**
  `Ledger::live_dispatches` used to return only a dispatch id, run id
  and pid, so `Coordinator::start` adopted every surviving dispatch
  with `session_id: "unknown"`, no parent and depth 0 — even though the
  ledger row already carried its real session and reservation. A
  restart silently widened the per-session cap, because everything
  adopted after it shared one session no cap was ever configured for.
  A new ledger migration (v12) adds `source`, `agent_id`,
  `parent_dispatch` and `depth` columns to `dispatches` — the session
  and the reservation were already columns — and `live_dispatches`
  returns all of it, so adoption carries the real session, parent,
  depth and reservation forward across a restart, and the caps that
  bound before it still bind after. A row written before this
  migration reports its new columns as genuinely unrecorded rather
  than guessed root/depth-zero (`Attribution::PreMigration`), and
  `relais coordinator status` counts those dispatches apart
  (`adopted_pre_migration`). A hook-admitted spawn still writes no
  ledger row at all, so it is never adopted — a real limit of that
  path's design, stated in SPEC §23 and the README rather than
  papered over.

- **The per-session agent cap binds on the hook path.** A spawn's seat
  used to be given back on the Agent tool's `PostToolUse`, taken to be
  the agent's end. It is not: a real Claude Code 2.1.282 session showed
  an async spawn's `PostToolUse` arriving ~100ms after its `PreToolUse`
  with `duration_ms: 8` and `tool_response.status: "async_launched"`,
  while the agent ran 6–16 seconds more — so every seat came back at
  launch and `max_active_agents_per_session` admitted agents past the
  cap. The seat now follows the agent: admitted on `PreToolUse`, bound
  on `PostToolUse` to the agent its `tool_response.agentId` names (the
  only payload that names a tool call and its agent together), and
  given back on that agent's `SubagentStop`, found by session and agent
  id. A synchronous spawn, whose `SubagentStop` arrives before its
  `PostToolUse`, is handled too: the coordinator remembers the stop and
  the late bind ends the dispatch at once. An agent whose
  `SubagentStop` never arrives holds its seat until its lease lapses —
  a cap that over-counts for that long, never one that under-counts.
  `hook::event::ToolCallPhase::Post` now carries `launched_agent`, the
  only phase that can.

- **A test's short-lived temp directory (`test_support::short_temp_dir`)
  is now removed on drop, panic or not**, instead of by a trailing
  `remove_dir_all(...).ok()` a test body may never reach — the case that
  happens most while a feature is being developed, and the one that
  filled a 466 GB volume and stopped a session outright. `relais doctor`
  now also counts the directories already stranded on the machine by the
  old pattern, the way it already reports retained run worktrees; the
  guard only stops new ones. (The prefix it counts became
  `test_support::SCRATCH_PREFIX` in the entry below, which is the one
  shape both halves now agree on — this entry said `/tmp/relais-*` while
  it was the only prefix there was.)

- **The three integration suites (`hook_respond.rs`, `portable_scenarios.rs`,
  `release_scenarios.rs`) get the same drop guard `short_temp_dir` gives
  the library's own tests, instead of building their own `/tmp/rl-hook-*`,
  `/tmp/rl-pt-*` and `/tmp/rl-it-*` worlds with no cleanup at all.**
  Measured before this change: 1057 stray directories under `/tmp`, every
  one of them from these three suites, while `relais doctor` reported
  none — its stray scan counted only the `relais-*` prefix
  `short_temp_dir` used, never the suites' own hand-rolled prefixes. A
  test crate under `tests/` cannot see a `pub(crate)` item, which is why
  the suites had rolled their own worlds to begin with, so
  `test_support` is now `pub` (nothing here runs on a production path)
  and every scratch directory a test can strand — the library helper's
  and all three suites' — carries one prefix, `test_support::
  SCRATCH_PREFIX`, that the guard, the suites and doctor's scan all read.
  `short_temp_dir` adopted the suites' shorter `rl-` prefix rather than
  the other way around: these directories hold Unix sockets, and a
  socket path is capped near 104 bytes on macOS. Each suite gained a
  test proving its own world's directory is removed after a panic inside
  `catch_unwind`, and a second proving that world is counted by
  `doctor::count_strays` (now `pub` for exactly this) — the assertion
  that would have caught the present hole.

## v0.4.0

### Added

- **A hook payload now parses into a typed `HookEvent`.** `relais::hook::event::parse`
  turns the bytes a Claude Code hook receives on stdin into `SessionStart`,
  `SessionEnd`, `SubagentStart`, `SubagentStop`, an `AgentToolCall` (the
  Agent tool, or its legacy name `Task`, at any of the three tool-scoped
  phases), or `NotOurs` — the one case for a tool event on any other
  tool, and for a payload that is not JSON, is not an object, names no
  event, names an event this binary does not know, or exceeds a
  one-mebibyte cap. It never fails outward: a hook cannot refuse to
  answer. Fields the crate has no use for (`cwd`, `effort`,
  `permission_mode`, `transcript_path`, and more a future harness
  release will add) are deliberately not rejected, unlike this crate's
  usual `deny_unknown_fields` habit — every one of the nine payloads
  transcribed under `crates/relais/tests/fixtures/hooks` parses, a test
  that walks that directory rather than naming files so a payload a
  later probe run adds is covered automatically. The session, tool use,
  agent, agent type and prompt each get their own newtype (`SessionId`,
  `ToolUseId`, `AgentId`, `AgentType`, `PromptId`) so a function taking
  two of them cannot be called with them swapped. This package decides
  nothing, admits nothing and records nothing — it only establishes
  what a payload IS.

- **`relais doctor --probe-hooks` captures what Claude Code's hooks
  actually send, from a real session.** `relais hook --probe --record
  <dir>` is a record-only handler: it reads one hook payload on stdin
  and writes it verbatim, deciding nothing about its shape — a hook that
  exits non-zero or writes to stdout can block or alter the tool call
  that triggered it, so the handler cannot fail whatever it is handed
  (invalid JSON, an oversized payload, an event it was not wired for all
  still record and exit 0). `--probe-hooks` wires that handler into a
  throwaway settings file for the seven targets relais will use —
  `PreToolUse`/`PostToolUse`/`PostToolUseFailure` on the Agent tool,
  `SubagentStart`, `SubagentStop`, `SessionStart`, `SessionEnd` — runs
  one real `claude -p` session that forces a nested agent call, and
  writes a compatibility record naming the Claude Code version observed
  and which fields each target's payloads carried, reported as what was
  seen rather than what was expected. `relais doctor`'s normal report
  now flags that record as stale when the installed Claude Code no
  longer matches the version it names. The probe has its own `make
  probe-hooks` target — it needs a real Claude Code, costs money and
  touches the network, so it is never part of `make check`.

- **`relais install --claude --hooks` wires the live hook into
  `settings.json`, and `relais doctor` proves it actually refuses.**
  Until now `relais install --claude` wrote four owned files and never
  touched `settings.json` at all, so enforcement was one hand-edit away
  from existing and read, to anyone who had not made that edit, exactly
  like enforcement that was in force. `--hooks` (requires `--claude`,
  preview-first like every other install action) adds one relais
  handler on each of the seven targets the compatibility matrix names —
  the three tool-scoped events matched to the Agent tool and its legacy
  name `Task`, the four lifecycle events matched to nothing — recorded
  as the absolute path of the running relais binary, never a bare name
  PATH could fail to resolve. `settings.json` is a file a person
  maintains by hand, not a marked, hash-checked block like the agent and
  skill files, so every write round-trips the file through `serde_json`
  first (`preserve_order` stays off, so keys sort and
  `canonical_json_hash` stays stable) and refuses to write at all when
  the file cannot be re-rendered byte for byte — nothing is written, and
  the fragment to paste in by hand is printed instead. The single
  tolerated difference is the trailing newline `serde_json` does not emit
  and editors add; the file is written back with the tail it arrived
  with, and trailing blank lines or a `\r\n` tail are refused like
  anything else relais cannot reproduce. A handler someone else already
  has on one of these events is joined into rather than duplicated beside
  when it sits on the matcher relais installs — an entry on a different
  matcher gets its own, since widening somebody else's matcher would
  change which tool calls their handler sees. A re-run says the file is
  already current; uninstall removes only the leaf command relais itself
  added, never an entry object at that granularity, because relais cannot
  tell an entry it left empty apart from one that was already empty when
  it arrived; and a settings.json relais cannot READ is an error, never
  treated as an absent file to be replaced with one relais composed.
  `relais doctor`'s ordinary run now reports the live hook by exercising
  it: it spawns the exact command recorded in `settings.json` with a
  fixture `PreToolUse` payload on stdin, its config and state
  directories redirected to a scratch environment configured to refuse
  when the coordinator is unreachable, and distinguishes nothing
  recorded, a recorded hook that refused, a recorded hook that ran but
  did not refuse (the dead-guard case that looks installed and enforces
  nothing, reported with how it ended) and — kept apart from that
  verdict — an exercise that could not be staged or spawned at all, where
  what the hook would do is reported as unknown rather than guessed.
  Every settings.json write goes
  through the existing atomic stage-and-rename, so a settings.json that
  is a symlink is replaced rather than written through, and a plain
  `relais install --claude` (no `--hooks`) still reads and writes
  nothing under that name.

- **A hook now decides what to say about one event, purely.**
  `relais::hook::decide::decide` takes the typed event, the machine's own
  admission settings and whatever the coordinator answered, and resolves
  to one of exactly two things: `HookAnswer::Silent`, or
  `HookAnswer::Refuse { reason }` naming what was exceeded and what the
  person can do about it — never an affirmative answer, since a hook that
  said yes on a person's behalf would override their own permission
  settings. Only a spawn still in `PreToolUse` is ever refused; every
  other event, `PostToolUseFailure` included (it has never fired in five
  probe sessions), resolves silent. A coordinator that could not be
  reached is handled by the stance `HookAdmissionSettings::on_coordinator_unreachable`
  already names, rather than guessed at here, and `decide_or_silent`
  catches any panic and turns it into silence rather than leaving a tool
  call unanswered. The function reads no clock, touches no filesystem and
  makes no network call, so every reachable case is exercised by a
  table-driven test rather than sampled.

- **Labelling reads a task's recorded outcome, not just its run's
  terminal state.** A task whose latest recorded outcome is `reverted`
  or a confirmed regression is never a positive label, whatever its
  run's state said — labelling is a pure, exhaustive function over both.
  A training example now carries what the outcome said: whether the
  change stood, and a correction's magnitude when one was recorded. The
  sampling unit is the task, not the run, so a task retried to
  acceptance contributes one example, not one per attempt. A task
  accepted through a person's approval rather than verification alone
  is labelled honestly — the example records which route accepted it —
  and does not earn the positive label verified acceptance requires.
  `relais feedback` now records an outcome for an accepted run that
  carries no receipt, the case a person's approval creates for a run
  interrupted before verification ever wrote one; a receipt, whenever
  one does exist, is still checked against a `--candidate` that
  disagrees with it. The ledger's `outcomes.candidate_sha` gains a
  migration (v10) making that optionality explicit and tested. The
  label policy is versioned (`LABEL_POLICY_VERSION`), and the dataset
  and artifact schema versions move with it (dataset v3, artifact v4)
  so a dataset or artifact built under the old rule is distinguishable
  from one built under this one.

- **An evidence row says what it is and what it is about.** `kind` was
  free text; it is now a typed value covering every kind this ledger has
  ever stored (`check_log`, `context_manifest`, `worker_result`,
  `candidate_patch`, `review_result`, `receipt`, `setup_log`) plus two
  this package introduces (`external_attestation`, `human_sign_off`) —
  a stored name this binary does not know now reads as a corrupt row,
  never silently dropped or coerced. A row can also name the tool and
  external id it came from and the subject and acceptance criterion it
  is about; all four are optional, so every row relais already writes,
  and every row written before this package, reads unchanged. The
  evidence table gains these columns in their own migration (v11),
  proven against a ledger built at exactly the prior schema version.
  `relais evidence attach` records one such row — evidence a tool
  outside relais produced, against a run and, optionally, the criterion
  it answers — and decides nothing about it: no criterion is marked
  met, no run's state changes, no gap clears. It refuses a run it does
  not know and a criterion id the run's contract does not declare,
  naming the ids it does. `relais explain` now prints evidence through
  this typed row rather than the positional tuple it read before.

- **A declared criterion can name an amont gate as its evidence.** A new
  `Evidence::AmontGate { gate }` sits alongside the named check, test,
  review and sign-off a criterion could already declare, and settles the
  same way every gap already does: relais asks amont's own documented
  interface, `amont attest covered <gate>`, on the candidate's own tree
  — never by reading `refs/notes/amont-attest`, parsing an attestation
  format, or verifying a signature here. The gate and its attestation
  stay amont's to own. A gate amont reports covered is met and
  independent (it ran outside this run, and a valid signed attestation
  is amont's own verdict), and records an external-attestation evidence
  row against the run and the criterion it answers, naming amont as the
  tool and the candidate SHA as the subject. amont's interface is
  fail-open by design — it prints nothing and exits 0 whether an
  attestation is absent or one whose signature failed to verify — so a
  gate not reported covered is a gap through the same mechanism that
  already refuses gaps, never a second acceptance path and never a
  silent pass; its message says it cannot tell which of the two amont
  meant, and names `amont attest covered` as the command a person can
  run to see the same answer. amont being absent, too old for the
  subcommand, or failing any other way is likewise a gap naming the
  cause relais actually observed, never a silent pass and never a
  crash.

- **The reviewer is asked about stored facts, not only computed
  ones.** Every finding the review loop missed over v0.4.0's packages
  shared one shape: a second record of a fact, left disagreeing with the
  first — a ledger row written without its file, a receipt still naming a
  gap a person had answered, two hand-written copies of one query. The
  prompt now asks, for every fact a change records, where else that fact
  is already written and whether the change keeps them in step; and, for
  every fact it reads, whether the newest row matching a state is really
  the event that caused it, since a retired worktree appends a same-state
  transition after a run is already terminal.

- **A person's answer to `relais decide` now ends the run they
  answered.** `--answer approve` moves the run to `accepted`, and
  `reject`, `revise`, `decided` and `abandon` all move it to
  `cancelled` — a run a person answered is no longer reported as still
  awaiting one. The record says who judged it: an accepted run's
  transition carries `decision_approved` when a person approved it,
  distinct from the `checks_and_review_passed` the runner itself writes,
  so nothing downstream has to guess who vouched for a candidate.
  `relais decide --answer approve --criterion <id>` additionally records
  a human sign-off against one declared acceptance criterion and
  re-seals the run's receipt with it — refused when the contract
  declares no criterion with that id, naming the ids it does declare. A
  mandatory criterion whose evidence is a human sign-off still ends a
  run `needs_decision` without ever launching a reviewer for it; that
  answer, and nothing else, is what clears the gap it raised.
  `relais feedback` accepts a person-accepted run exactly like a
  relais-accepted one, since both are simply `accepted`. `relais report`
  now prints accepted tasks judged by relais and judged by a person as
  two separate counts, and its `cost per accepted task` line names the
  counts behind the denominator it used.

- **A contract can now declare which check, test, review or sign-off
  settles an acceptance criterion.** An acceptance entry is still a
  bare string, exactly as before, or a declared criterion carrying a
  statement, an optional id, whether it is mandatory, and its evidence:
  a named check from the verification profile (`CommandSpec` gains an
  optional `name`), a test recorded as pre-existing, human-added or
  model-added, an LLM review, or a human sign-off. A declared criterion
  naming a check no profile defines is refused at preflight, before any
  dispatch. A mandatory criterion whose evidence never produced anything
  to check becomes a gap in the existing verification report — refused
  by the mechanism that already refuses gaps — rather than a second
  acceptance path; a criterion settled only by a model-added test or an
  LLM review is still accepted once the checks pass, because a model
  writing the test that judges its own work is not independent evidence
  about it. A mandatory criterion asking for a human sign-off is always
  a gap for now: relais has no record of a person signing anything, and
  reading its answer off the passing checks would report a sign-off
  nobody gave. The receipt now records, per criterion, whether it was
  met and by which evidence, plus a summary of how independent the
  mandatory criteria's evidence was — for a decomposed run too, settled
  against the root contract its assembled revision was verified on. A
  contract written entirely in bare strings hashes exactly as it did
  before this change.

- **A usage event now says what produced it.** Every recorded dispatch —
  a worker attempt, the reviewer, the planner — carries its phase
  (`initial`, `repair`, `escalation`, `review`, `planning`,
  `integration`), the dispatch's own elapsed time, the model and effort
  the route asked for beside the one the harness actually reported
  running, and the harness identity. `relais report` prints a run's cost
  broken down by phase, each figure labelled with its completeness, so a
  reviewer that outspent its worker shows up as such rather than
  disappearing into one undifferentiated total.

- **A contract limit it does not write no longer narrows anything.**
  `limits.attempts` and `limits.wall_seconds` defaulted to 3 and 1200,
  and the effective authority is the intersection of repository and
  contract — so a repository that raised its wall clock to 2700 s kept
  watching workers killed at exactly 1200, twice on the machine that
  raised it, both times read as a model running long. Both fields are
  optional now: absent means the repository's, and what a contract does
  write still narrows and still cannot broaden. **A contract that omits
  `limits` hashes differently than it did**, because the block no longer
  materializes into its canonical form; one that writes them is
  unchanged.

- **`relais decide` answers a run that is waiting for a person.** A run
  landing on `needs_review`, `needs_decision` or `interrupted` now opens
  a decision record the moment it does — the same transaction as the
  transition that raised it, so a run can never be waiting without one.
  `relais decide <run> --answer <approve|reject|revise|decided|abandon>
  --actor <who> [--note <text>] [--successor <run>]` records who decided
  what and when, unblocking `relais report`'s "open decisions" heading
  and giving `relais explain` the resolution and how long it waited.
  `approve` is refused, naming the gaps, while the run's verification
  still carries them — waiving a gap is a policy or contract change, not
  a CLI flag.

- **`relais report --by <dimension>` compares like task classes instead
  of blending every task into one number.** `--by task-class|tier|model
  |policy|repository` groups the window's tasks into cohorts; each
  cohort line carries its task and standing counts, cost per accepted
  change, acceptance rate over tasks that reached a terminal state (a
  task still in flight is reported separately rather than counted as a
  failure), escalation rate, review-correction rate printed with its own
  denominator (tasks whose reviewer actually ran, not every task),
  median duration, regressions and pending feedback. A task with no
  known value for the dimension lands in a named `unknown` bucket rather
  than being dropped. Omitting `--by` leaves the report exactly as it
  was; the JSON gains one `cohorts` key beside the existing ones.

- **Machine settings now carry what a hook-admitted agent needs that no
  other field states.** `MachineSettings.admission` is a new, optional
  `[admission]` table: `binding_lease_secs` (how long a binding may be
  held before it lapses, default 120), `dispatch_reserve_micros` (what
  one dispatch reserves against its session's money, default zero —
  observation, not refusal), and `on_coordinator_unreachable`, a named
  `carry_on`/`refuse` choice rather than a boolean, defaulting to
  `carry_on` so a restarting coordinator does not turn into every agent
  being refused. The agent and depth caps already on `ConcurrencyLimits`
  are not redeclared. A `machine.toml` written before this table existed
  still parses unchanged. `ids::derive_dispatch_id(session, tool_use)`
  and `ids::derive_run_id(session)` are new pure functions — the same
  inputs always derive the same identity, reading no clock, counter or
  environment — so a hook that fires twice for one tool call derives one
  `DispatchId`, not two.

- **A dispatch can now be bound to a hook-admitted agent, which has no
  process id to check.** `AdmissionState::bind_agent_lease` binds a
  dispatch to an `agent_id` on a lease held for `agent_lease_ttl`
  (`set_agent_lease_ttl`, default `DEFAULT_AGENT_LEASE_TTL` = 120s,
  mirroring `binding_lease_secs`) rather than a pid the process table can
  check, coexisting with the existing pid-checked `bind` rather than
  replacing it — the hook path never reports a pid, so the old `bind`
  simply cannot serve it. Reconciliation reports a lapsed lease as its
  own `ReconcileReport::expired`, distinct from `dropped` (a process
  found dead) and `unbindable` (a pid-bind that never arrived): the
  first says a hook stopped reporting, the second says a process ended,
  and conflating them would lose that distinction. Every binding this
  way carries a `Provenance` — `Known`, `Inferred { basis }` or
  `Unknown` — because nothing in a single hook payload joins the tool
  call that admitted an agent to the agent that then ran (the spawn
  carries no `agent_id`, the start carries no `tool_use_id`). The new
  `relais::hook::pairing::pair` makes that join from arrival order: a
  spawn with exactly one `SubagentStart` waiting behind it pairs as
  `Known` (`tests/fixtures/hooks-concurrent` recorded five overlapping
  agents whose spawn was, every time, immediately followed by its own
  start), and a start arriving with more than one spawn still waiting
  pairs the oldest as `Inferred`, naming the ambiguity as its basis — a
  case no recorded session has produced, so its test is built from an
  invented sequence rather than a fixture. `StatusSnapshot.leased_agents`
  reports every such binding alongside `bound_processes`, so a reader of
  a snapshot can tell which kind a dispatch's binding is.

- **`relais hook`, run with no flags, now answers for real.** It reads
  one payload on stdin, asks the coordinator about a spawn (only a
  `PreToolUse` on the Agent tool — every other event is answered with
  no call at all), applies the existing pure `hook::decide::decide`,
  prints a refusal to stdout when there is one and nothing at all when
  there is not, and on a refusal withdraws the request it asked about
  so a refused spawn is never left holding a reservation. The command
  exits 0 on every path — a payload that is not JSON, an unreachable
  coordinator, a missing or invalid machine.toml, a panic anywhere
  inside — because a non-zero exit from a hook fails the tool call it
  was watching, and a relais that cannot answer must look exactly like
  one that had nothing to say. Every firing is journalled as one JSON
  line to `hook_journal.jsonl` under the state directory, created
  owner-only (mode 0600) since a payload names a person's transcript
  path and working directory. The machine's `binding_lease_secs` now
  governs the lease a hook-admitted agent is actually held on:
  `coordinator::Coordinator::start` reads it from machine.toml and
  calls `set_agent_lease_ttl` before serving, so it no longer merely
  mirrors `DEFAULT_AGENT_LEASE_TTL` by hand.

- **The first spawn of a session now registers its own run, so the
  caps `relais hook` enforces are reachable at all.** Every session
  `relais run` had not already started found no run on record at its
  first spawn, and `request_admission` refuses an unregistered run
  outright — so the hook answered `UnknownRun` for every ordinary tab,
  regardless of any cap, and no cap had ever been observed refusing a
  spawn on the hook path. `hook::respond::ask_coordinator` now derives
  that session's own run id exactly as `admit` did, registers it with
  no budget, agent-cap or depth override, and retries the admission
  once — at most once per firing, since a hook cannot hold a tool call
  open. An unreachable coordinator is never registered against: that
  failure stays `CoordinatorAnswer::None`, resolved by
  `on_coordinator_unreachable` as before. Registering cannot resurrect
  or launder a run: the id is always the one the hook derives from the
  session in hand, never one a caller supplied.

  For that cap to count agents rather than spawns, the seat has to come
  back when the call ends, and it now does: a `PostToolUse` or
  `PostToolUseFailure` on the Agent tool carries the same `tool_use_id`
  its spawn did, so the dispatch id derives identically and the end
  settles and releases exactly what the start took — no pairing, nothing
  remembered between firings. Settled with `None` rather than a figure,
  because a hook payload carries no usage: that books the reservation as
  a lower bound and marks the run uncertain, where zero would claim the
  agent was free. Without this the seat would lapse only with the unbound
  dispatch's five-minute grace, so `max_active_agents_per_session` would
  cap spawns per rolling five minutes while the refusal advised retrying
  "when a running agent finishes" — advice that would free nothing.

  Three limits of this path are stated rather than implied away, in SPEC
  §23 and the README's known limits. **Depth is not enforced**: nothing
  in one payload joins a spawn to the dispatch it descends from, so every
  hook-admitted spawn is requested at depth 0. **No money limit is
  enforced**: the registered run carries no budget and the coordinator
  refuses on budget only for a run that has one, so
  `dispatch_reserve_micros` above zero changes what a spawn reserves
  against an unbounded total and refuses nothing. **A cancellation is not
  durable**: `relais cancel` on a session's derived run holds until the
  next reconcile reaps it — 15 seconds — after which the next spawn finds
  no record, registers the run again and is admitted, because the
  cancellation lived in coordinator memory and nothing on disk tells a
  reaped-cancelled run from a session never seen.

### Fixed

- **A run whose attempt started and was killed before reporting any
  usage no longer reads as `$0 (actual)`.** `run_cost_completeness`
  folded an empty set of usage rows to `Actual`, so a run interrupted
  mid-dispatch — no usage event ever arrived — looked identical to a
  run that genuinely spent nothing. The ledger now tells the two apart
  by the run's own attempts: no dispatched attempt at all is a true
  zero; a dispatched attempt with no usage anywhere is `unknown`; a
  run that reported some attempts and started a silent one is an
  `incomplete lower bound`, not unknown, since what was recorded is
  still real. The rule rolls up through a work-package tree the same
  way cost already does. `docs/SPEC.md` §11 needed no wording change —
  it already said missing usage is unknown, never zero.

- **A journal write can no longer interleave with a concurrent one.**
  `append_journal` rendered its record with `writeln!`, which goes
  through `Write::write_fmt` and issues one write per formatted
  fragment — every brace, key, colon and value of the record, dozens of
  syscalls for one line. `O_APPEND` makes each individual write atomic
  in where it lands, never a group of them, so two hook firings at the
  same instant interleaved their fragments and left lines in
  `hook_journal.jsonl` that were not JSON. Measured in a real session,
  not inferred: the two lines that failed to parse were exactly the two
  spawns whose timestamps collided. The record is now rendered into one
  buffer, newline included, and written with a single `write_all`;
  folding the newline into the `writeln!` would have fixed nothing.

## v0.3.0

### Added

- **Every run belongs to a task.** A task is the stable identity a
  dispatch, a re-run and a `--revise` all share — the ledger's task spine.
  A pre-spine run gets one `task-legacy-<root run id>` task backfilled
  onto it, so nothing on disk loses its cost attribution.
- **`--revise` lets a run correct a task's contract** instead of starting
  a disconnected one: the new run inherits the task's identity, and its
  cost joins the same cohort as the attempts before it.
- **Feedback is now typed and dataset-readable.** `relais feedback`
  records an outcome — accepted unchanged, corrected, reverted or
  confirmed regression — attributed to the task and the exact candidate,
  so `relais report` can tell a still-standing acceptance from one later
  withdrawn.
- **`relais report` adds the per-task figure.** Alongside the existing
  run-based numbers, the report now carries one line per task, an
  accepted-task and standing-task count, cost per accepted task, cost per
  standing change, a pending-feedback count and a backfilled-task count —
  the primary metric denominated in tasks, so a task retried to
  acceptance is not counted as several cheaper successes. The JSON
  payload gains a `schema_version` field.

## v0.2.4

### Fixed

- **The reviewer reads the patch, because the patch is in its prompt.**
  A reviewer is launched with an empty tool allowlist — it reports, it
  does not act — and the prompt told it to read a file. The first time
  a review mattered it spent its whole wall clock being refused and
  answered nothing, so a run whose checks had passed ended
  `needs_review` with the attempt already paid for. The diff now travels
  in the prompt, fenced as data like every other thing the runner did
  not write, bounded at 192 KiB with the truncation stated in the text
  the reviewer reads.
- **A review has its own wall clock.** It used to inherit whatever the
  worker left of the run's, with a one-second floor: a worker that used
  its twenty minutes left the reviewer a second to answer in. A review
  is part of acceptance, so it gets five minutes of its own.

## v0.2.3

### Fixed

- **A decomposed run's package worktrees are swept too.** They hang off
  the root run's artifacts, under `runs/<root>/packages/worktrees/`, a
  layout `resume --retire` and the doctor count walked past — 1.9 GB on
  the first sweep. The scan now walks the runs tree by shape, so a
  worktree at any depth is found, retired and counted.

## v0.2.2

### Fixed

- **A leftover worktree is retired from its own `.git` link, not from
  the directory the run was launched in.** The first `resume --retire`
  on a real machine kept four legacy worktrees with "git could not be
  launched": each had been launched from a task worktree removed weeks
  earlier, and retirement ran git there. Every repository-level command
  now runs inside the leftover itself, whose link names the repository's
  common dir whatever became of the launch path; `retire` no longer takes
  a repository directory at all.

## v0.2.1

The first days of running 0.2.0 from git worktrees, on a laptop, through
the reviewer. One change to how a grant is keyed: a trust grant is now
bound to the REPOSITORY — its `origin` URL, or its git common directory
— rather than to one checkout's path, so every `[trust."…"]` block
0.2.0 wrote changes key and must be re-issued from `relais plan` (0.2.0
hashed the checkout path into every grant, the origin-bound ones too).
`relais plan` prints the block, and prints which identity it is keyed on.

### Fixed

- **A run's status is a projection of its history.** `runs.status` was
  a column every writer had to remember to set, and one that drifted
  from the transition chain; it is now the `to_state` of the run's last
  transition, selected by one SQL expression every reader shares, with
  the column kept only as the fallback for a run that predates the
  chain. Every worker dispatch — initial, repair, escalation, a
  decomposed package's own — records a `running` transition
  (`worker_dispatched`), so a run reads `prepared -> running ->
  verifying -> accepted` instead of skipping the state it spends most
  of its life in.
- **A trust grant is bound to the repository, not the checkout.** The
  grant key hashed the canonical path of the directory `relais.toml`
  was found in, so a run started from a git worktree blocked on a grant
  the user had already issued from the live checkout, and each worktree
  asked for its own. The identity is now the `origin` remote URL when
  git reports one, else the canonical git common directory every
  worktree shares. `relais plan` prints `repository: <url>` or
  `repository: <common-dir> (no origin)` and `relais doctor`'s `trust`
  line names it the same way. Every grant 0.2.0 issued must be
  re-issued from `relais plan`; the serialized shape is pinned by a
  test so the next such change is a release note and not a surprise.
- **A run retains a named candidate, not a directory.** SPEC §8 listed
  a "retained worktree" among what a run delivers, and the runner kept
  the worktree of every run that did not accept: twelve runs left
  4.5 GB of `target/` and `node_modules/` under the state directory and
  a permanent `git worktree list` entry each. Every terminal state but
  `interrupted` now retires the worktree — the task one and a
  decomposed run's integration one alike: whatever the tree holds that
  no candidate of the run has named is snapshotted as
  `refs/relais/candidates/<run>/final` and exported to
  `candidate-final.patch` first, and only then is the directory removed,
  ignored build output included. The `worktree_retired` transition
  records the ref, the patch and the bytes reclaimed; a retirement that
  fails is `worktree_not_released` and never changes the run's outcome.
  An interrupted run keeps its worktree, because its tree may still be
  being written. `relais resume --retire` (or `--all --retire`) retires
  the worktrees older releases left behind, in both the
  `worktrees/<run>/…` and the legacy `runs/<run>/worktree` layout, once
  a run's dispatches are provably dead, and `relais resume <run>
  --retire` does so for one run, including one it has just reconciled.
  `relais doctor` counts what is still retained, with its size, and
  names the sweep.
- **A reviewer's findings under a Markdown heading are findings.** A
  review that listed three findings under `**Findings**` and closed with
  a "verified" section was read as having no verdict, and the run parked
  in `needs_review` with its findings unread. A findings block in any
  markup and any case is findings; `FINDINGS: none` on the last line is
  the one clean verdict; only an answer that declares nothing is
  unavailable. The reviewer is now told to end with exactly one of the
  two, and that it may only run read-only commands — the same run's
  reviewer had reported a denied `make check` as a finding.

## v0.2.0

A review of the whole crate against the fleet's decision records (2026-09-21)
found ninety defects; this release fixes them. Three are breaking: a trust
grant is now bound to the repository as well as the policy, so every
`[trust."…"]` block in `machine.toml` must be re-issued from `relais plan`;
the coordinator wire protocol changed, so a running coordinator must be
stopped (`relais coordinator stop`) before the first command of this
version; and the exit codes moved, so anything branching on relais's exit
status needs updating against [the table in
README.md](README.md#exit-codes) — `needs_decision` 2 → 8, `needs_review`
2 → 9, `budget_exhausted` 4 → 5, `interrupted` 4 → 6, `cancelled` 4 → 7,
unknown run 2 → 10, and "nothing to train on yet" 2 → 14.

### Added

- **A verification profile can declare the setup its commands need.**
  A verification worktree is a checkout of one revision and nothing
  else, so in a repository whose dependencies live in the tree (npm,
  pnpm, yarn, bun, uv, poetry, bundler, composer) the profile's commands
  found no `node_modules` or virtualenv there and could not run at all.
  `[[verification.profiles.<name>.setup]]` names the install step; it
  runs first, in every worktree the commands run in — the base, the
  task worktree, each candidate's copy — and stops at its first failure.
  It is executable authority like the commands: hashed into the trust
  grant, so declaring it asks for a new grant from `relais plan`, and
  never inferred — `relais doctor` and `relais plan` warn when a
  lockfile is at the root and a profile declares no setup, and relais
  never runs an installer that policy does not name. The setup's
  programs join the toolchain identity a cached baseline is keyed on, a
  cached baseline skips the base's setup but not the task worktree's,
  and every setup log is evidence in the ledger, never a passed check.
  A setup that does not succeed in a worktree the run owns ends the run
  `blocked (verification_setup_failed)` before a worker is launched; at
  a candidate it is a verification gap and the run ends
  `needs_decision`.
- **A baseline that cannot run is blocked before a worker is
  dispatched.** The first run on an npm repository spent two worker
  attempts against `sh: react-router: command not found` — every check
  exited 127 at the base and at each candidate alike — and ended
  `failed: same failure on an unchanged candidate`. A check that ends
  127 (the shell's "command not found"; a program relais itself cannot
  find is recorded the same way, in the log and in the outcome, instead
  of interrupting the run) is now an *unrunnable* check, not a failing
  one. At the base that is the absence of a verdict: the run ends
  `blocked (baseline_unrunnable)` with no worker launched, the base's
  logs kept as evidence, nothing written to the baseline cache, and the
  remedy named — the setup block to declare when a lockfile is present
  and none is, or, when a setup is declared and succeeded, the setup to
  look at rather than another install step. At a candidate, 127 stays
  the candidate's own failure, repaired like any other.

### Architecture

- **The module graph has no cycles, and a check keeps it that way.**
  `policy`, `route`, `context` and `adapter` each reached into the next
  and back again, as did `ledger` and `runner`, so none of the six could
  be read or tested on its own. The lifecycle's `State` and `Reason` now
  live in a leaf `lifecycle` module the ledger, the report and the
  learning dataset can name without depending on the runner; the glob
  predicates over a contract's write scope live beside the contract; the
  default context budget belongs to `policy`, which hashes it.
  `make lint` and CI run `scripts/check-module-cycles.py`, which fails on
  any cycle and names the files that close it.
- **Policy decides, and touches nothing.** Deciding what a run is
  authorized to do was mixed in with scanning `$PATH`, running
  `<tool> --version`, walking the filesystem for a `relais.toml` and
  writing the init template. Those effects moved to two modules named for
  what they answer — `tooling` for what is installed on this machine,
  `repo` for the policy file on disk — and the same check asserts that
  `policy` names no filesystem, process or environment API.
- **The backend contract belongs to relais, not to its Claude adapter.**
  The `Backend` trait and everything crossing it (`LaunchSpec`,
  `LaunchResult`, `UsageReport`, `Capabilities`, `TurnCeiling`) are a
  `backend` module a second provider can implement without touching the
  adapter, and the generic process supervision sits in `procs` with the
  rest of the platform vocabulary.
- **A route, a launch and a check each report one outcome instead of a
  bag of flags.** Routing returns a route or a refusal carrying at least
  one blocker, so a blocked task can no longer be reported with nothing
  blocking it — and it now prints its reasons rather than only its codes,
  as does a route whose model policy does not name. A process reports
  `Exited(code)`, `TimedOut`, `Cancelled` or `Signalled`, so a check
  killed by the clock is no longer indistinguishable from one killed by a
  signal, and a dispatch's cost is either a reported figure (with whether
  it already covers subagents) or unknown — never an inclusive nothing.
- **`ScriptBackend` is gone.** A public, process-spawning backend that
  nothing referenced, documented against a `relais doctor --dry` flag
  that does not exist.

### Coordinator and admission

- **The coordinator wire protocol is a union, and a stale daemon is now
  detected instead of misunderstood.** Every answer used to be the same
  `ok` with a `known` flag, and "I have never heard of that dispatch"
  looked exactly like "done" to every caller: a worker that bound after
  the daemon re-elected ran on with no seat, no reservation and no PID on
  record. Each outcome is its own reply now, no caller has a catch-all
  arm left, and a `ping` carries the protocol version — so a daemon left
  running from an older install is named at the first call, with the
  `relais coordinator stop` that fixes it, rather than answering in a
  shape this version reads as success. **This is the breaking change in
  the release: stop any running coordinator before the first command of
  this version.**
- **A coordinator that cannot see what is already running refuses to
  start.** It adopted the ledger's live dispatches with
  `unwrap_or_default()`, so a busy database read as "nothing is running":
  every seat was granted a second time and every reservation was lost. It
  now reports the ledger error and starts nothing, leaving no endpoint
  and no lock behind for a client to find.
- **Heavy local commands and indexing share one limit again.** Both come
  out of `max_heavy_commands`, but they were counted separately, so each
  could fill the limit on its own and the machine ran twice the load
  configured — with the overshoot only half reported in
  `relais coordinator status`. Caps are enforced and reported per group
  now, and a `max_heavy_commands = 2` really is two.
- **A run cancelled while a dispatch waited in the queue no longer
  launches it.** A queued request that reached the front while its caller
  was polling was granted without re-checking cancellation. The seat and
  the reservation now come back the moment the caller asks.
- **Idle-exit and shutdown stop mid-flight work being dropped.** The
  daemon decided it was idle under its lock and unlinked its socket after
  releasing it, so a registration served in that window was accepted and
  lost; and the shutdown flag was only read after a connection had been
  accepted, which then got no answer at all ("EOF while parsing"). The
  decision and the flag are now one step, every connection already
  accepted is answered "shutting down" so the caller retries, and the
  socket and the lock go only once nothing is being served.
- **Cancelled workers are signalled off the admission lock, and only if
  their process is still alive.** Cancelling a run sent `SIGTERM` from
  inside the lock, without the liveness check lease reconciliation
  already did — so a recycled PID could be signalled and every other tab
  waited on the syscall. `relais coordinator status` now also lists each
  bound process and how old the check behind it is, which is the closest
  thing to proof that a PID is still the worker it was.
- **A signal the operating system refuses is no longer recorded as
  sent.** `terminate` and `kill` discarded their result, so a cancelled
  dispatch could be marked as asked to stop when nothing had been
  delivered, and a PID that had been recycled (`EPERM`) exhausted the
  escalation ladder and was reported as cancelled. A delivery that could
  succeed later is retried on the next reconcile; one that never can —
  the process is gone, or it is not ours — stops there and says which.
- **The endpoint is never world-connectable, not even for a syscall, and
  only this user may talk to it.** The socket was created with the
  process umask applied (0755 by default) and narrowed a moment later, in
  a window where a protocol carrying `shutdown` and `cancel_run` was
  reachable. It is now bound owner-only, its directory is owner-only and
  verified, and the uid on the other end of every connection is checked
  with the kernel before a byte of the request is read.
- **A flood of connections costs a bounded queue instead of a thread
  each.** The accept loop spawned an unjoined thread per connection and
  could spin at full speed on an accept error that would never pass
  (`EMFILE`); it now hands work to a fixed pool that is joined on exit,
  backs off and stands down when descriptors run out, and skips the
  failures a retry does fix.
- **A run blocked by admission says whether the coordinator was
  unreachable or simply said no.** Every failed admission call was
  reported as `admission_unavailable`, which sent operators looking for a
  dead daemon that was answering perfectly well. Admission errors are
  typed now, and a refusal is reported as `admission_refused`.
- **A worker whose bind the coordinator does not recognise ends the
  attempt instead of finishing unmanaged.** Its usage is settled and
  recorded first, and the run is blocked with the reason.
- **A withdrawn request no longer costs a run one of its agents.**
  Abandoning a request that had been admitted but never launched settled
  it as a finished dispatch, which spent an aggregate agent slot for the
  rest of the run and made the same dispatch ID unusable.

### Ledger, policy and contracts

- **BREAKING: a trust grant is bound to the repository, not just to the
  policy text.** A grant used to be keyed by the hash of `relais.toml`
  alone, so any other repository whose policy hashed the same — and the
  policy `relais init` writes is public and identical everywhere — ran
  its verification commands under a grant nobody had reviewed for it. The
  key is now a hash of the pair (authority hash, repository), where the
  repository is its canonical root path plus its `origin` remote URL when
  git reports one. Every existing `[trust."…"]` block stops matching and
  must be re-issued: `relais plan` prints the block to review and paste,
  including a new optional `repo = "…"` field that says which repository
  the grant is for, and `relais doctor` now has a `trust` line saying
  whether this repository is granted and what the other grants on the
  machine are for.
- **BREAKING: a trust grant must name its reviewer.** `reviewed_by` was
  optional and never read, so a grant nobody had signed counted as
  reviewed. It is required, and `granted_at` is parsed at the boundary
  (RFC3339, or a plain `YYYY-MM-DD`) rather than stored as whatever text
  was there; an invalid grant is a named error from `run`, `plan` and
  `doctor` instead of a valid-looking one.
- **The deny floor is a floor.** The permissions documentation promised
  that a worker cannot commit, merge, push or publish whatever else is
  configured. `disallowed_tools = []` in `machine.toml` quietly replaced
  that list with nothing. The shipped denials are now merged into
  whatever the machine adds, so naming `disallowed_tools` can only widen
  the deny list, never shorten it.
- **The authority hash covers the whole policy by construction.** It
  enumerated its fields by hand, so a new `relais.toml` control was
  executable authority outside the hash and a grant reviewed before it
  survived. It is now taken over the serialized policy minus an explicit
  exclusion list (the schema version), with a test asserting exactly
  that.
- **A migration is all-or-nothing, and two first runs no longer race.**
  Each schema step ran as loose statements with no transaction: a crash
  in the middle of the v3 rebuild left a half-built table that made every
  later `relais` command fail with "table already exists", and two
  processes opening a fresh ledger could both decide a step was
  unapplied. Each step is now one immediate transaction covering its DDL
  and the row that records it, re-checked inside the lock.
- **Two relais processes can open the ledger at the same moment.**
  `PRAGMA journal_mode = WAL` takes a lock SQLite refuses without
  consulting the busy handler, and it ran before the busy timeout was
  even set, so one of two simultaneous openers died with "database is
  locked" before reading a row — the coordinator starting alongside a
  run is exactly that case. The timeout is set first and the mode change
  is retried against the mode actually in force.
- **A transition and the run status it implies are one write.** They were
  two; a process killed between them left a run whose history said
  `accepted` while its status still said `verifying`, and `relais resume`
  then overwrote the accepted run as `interrupted`.
- **A declared write scope is validated where the contract is read.** The
  globs were kept as plain strings and compiled only after a worker had
  run and been paid for, so a mistyped pattern surfaced as a git error at
  the end of an attempt. A scope is now compiled at parse time, and an
  absolute pattern, a `..` segment or a glob that will not compile is a
  contract error naming the pattern. A contract also carries its kind and
  its scope as one value, so an `inspect` with a write scope and a
  `change` without one cannot be built at all.
- **Spending ceilings are money, and the arithmetic saturates.** They
  were raw integers, unvalidated, and the per-package budget was computed
  as `ceiling - spent`, which near the extremes wraps into a number that
  reads as an unlimited budget. Ceilings are parsed into checked amounts,
  a negative one is refused by name, and every remaining-budget
  subtraction saturates at zero.
- **Ledger rows leave the adapter as values.** The stored contract came
  back as raw JSON with an unparseable one silently becoming an empty
  objective, a run's packages came back as untyped status strings, and
  live dispatches as three-element tuples with a bare integer pid. They
  are now a parsed `TaskContract` and tier, a typed child-run record, and
  a dispatch record with real identifiers — and a row this version cannot
  read is reported as corrupt rather than quietly dropped. `relais
  dataset build` now says which runs it could not read instead of leaving
  them out in silence.
- **Identifiers take their inputs.** Run and dispatch ids read the wall
  clock, the process id and a process-global counter from wherever they
  were called, and a clock before 1970 aborted the process. They are
  minted from a source built once at start-up, and a clock that far wrong
  is a reported error. The id format is unchanged.
- **A malformed `machine.toml` stops the coordinator instead of becoming
  the defaults.** `relais coordinator daemon` read the file best-effort
  and fell back to default concurrency limits — which are wider than any
  file would state — when it would not parse. An absent file still means
  defaults; an unreadable or invalid one is now an error.
- **A stored state or reason this version does not know says so.**
  `State::parse` and `Reason::parse` return an error naming what was read
  and what was found, rather than an empty option a caller can mistake
  for "nothing recorded".
- **An inclusive cost total covers its whole subtree.** The
  double-counting guard looked one generation up, so a grandchild of a
  provider total that already included it was added again. It now walks
  the ancestor chain, in `relais report` and in the daily ceiling alike.
- **A replaced contract revision is recorded as replaced.** The
  `superseded_by` column existed and nothing ever wrote it; a new
  revision now closes the ones it supersedes in the same transaction that
  records it. `changed_controls` also counts a changed decomposition as a
  scope change — a work plan partitions the declared scope, so replacing
  it changes what may be written and by whom.

### Runner

- **A decomposed run no longer spends its ceiling twice.** The reviewer of
  an assembled candidate was handed a spend of zero, so a run whose work
  packages had already used the whole `per_run` ceiling still bought a
  review on top of it — a 100-micro ceiling could spend 200. The review is
  now judged against what the run has actually spent, read from the ledger,
  and a run past its ceiling ends `needs_review` with the reviewer never
  dispatched.
- **A repair worker the harness refused says which tools to grant.**
  "The worker produced nothing" was measured against the BASE revision, so
  from the second attempt on the previous attempt's changes made a refused
  worker look productive: the run reported a recurring failure and bought a
  stronger model, instead of `blocked` with the missing permission named.
  It is now measured against the previous attempt's candidate.
- **A write lease the coordinator will not take back no longer strands an
  acceptable candidate.** Leases have no expiry, so one dropped socket call
  left the run's own finished dispatch on record as the worktree's writer
  and verification waited for it until the wall clock ran out — reporting a
  passing candidate as `interrupted`. The release is retried once, a
  failure is recorded as a `write_lease_not_released` transition, and
  verification never waits on a lease this run holds itself.
- **A coordinator that stops answering heartbeats ends the run instead of
  being ignored.** Cancellation reaches a worker only on the heartbeat, so
  a coordinator restart quietly made `relais cancel` a no-op for as long as
  the worker ran. Three consecutive unanswered heartbeats now end the run
  `interrupted` with reason `coordinator_unreachable`, evidence preserved.
- **The reviewer of an assembled candidate is sent to a patch that
  exists.** Its prompt named `candidate-latest.patch`, which only the
  single-worker path writes; a decomposed run exports
  `candidate-integrated.patch`. The patch to read is now part of the review
  request rather than a path assumed at the far end.
- **`verifying` appears in a run's history.** The state was assigned
  directly to the runner's own field, so the ledger never recorded entering
  it and the next row claimed to come from a state no row named.
- **An accepted decomposed run releases its integration worktree.** One
  permanent entry in `git worktree list` was left behind per accepted run.
  It is released under the same three conditions a task worktree is — the
  patch is exported, a ref names the revision, and the tree still holds
  exactly it — and kept, on the record, otherwise. A decomposed run that
  ended without integrating anything releases it too.
- **A receipt names every model the run paid for.** The planner's model was
  folded into `models_used` only when the assembled candidate happened to
  need a review, so a receipt could bill a model it did not name.
- **A review verdict is the reviewer's last word.** "findings: none"
  anywhere in the last five lines counted as a pass, so a reviewer quoting
  the phrase inside a finding was read as clean; and an answer with no
  verdict at all was reported as findings by default. The verdict is now
  the last non-empty line, and an answer that carries none ends the run
  `needs_review` saying so, never `accepted`.
- **An integration that cannot be read is an error, not an empty
  revision.** `git rev-parse HEAD` went unchecked after a fast-forward, so
  a failure produced `Ok("")` that travelled on as the integrated revision.
- **A work plan's own limits are bounded.** `packages x
  attempts_per_package` — both contract-supplied, and model output under
  `"decomposition": "propose"` — was an unchecked multiplication. The
  product saturates and each factor is now validated where the plan is.
- **A run that cannot record its evidence does not accept.** The review
  artifact was written best-effort and then hashed with the failure
  discarded, and check-log evidence rows were dropped silently. Writing an
  artifact and recording the evidence row that points at it are one
  fallible operation; a failure ends the run `needs_review` or
  `interrupted`, never `accepted` with evidence nobody can find.

### Adapter, verification and workspace

- **A worker that backgrounds something no longer holds the run open.**
  When a dispatch ended, its whole process group is now killed before its
  pipes are drained, on every path including a clean exit: a `npm run dev &`
  or an MCP server left behind inherits the worker's stdout, and reading
  that pipe used to block until THAT process ended — past the wall clock,
  with the write lease and the worktree still held. The result of the kill
  travels with the launch ("nothing left", "survivors killed", or the
  refusal), draining is bounded, and a file a descendant writes after the
  terminal result can no longer land in the tree at all. The same applies
  to verification commands, so a `cargo test` grandchild is never left
  running in a worktree about to be removed.
- **A prompt that did not reach the worker fails the launch.** The prompt
  was written by a detached thread whose result nobody read, so a harness
  that exited early read a truncated task and its answer was still
  recorded as a completed attempt. A partial write is now an interrupted
  attempt naming the write error — except when relais itself killed the
  process, where the cancellation or timeout stays the outcome.
- **An unreported model is a gap, not an agreement.** The adapter used to
  fill in the requested model when the harness named none, which made the
  substitution check structurally unable to fail. The effective model is
  now absent when the harness reports nothing, and a completed dispatch
  that cannot say which model ran blocks with `model_unverified` instead
  of being credited to the route it was supposed to test.
- **The worker gets an explicit environment.** Every launch starts from a
  cleared environment and receives an allowlist: the machine's own
  variables, the Anthropic, Bedrock, Vertex and Foundry credentials Claude
  Code documents, and proxy/CA settings. An ambient `GIT_DIR`,
  `GIT_WORK_TREE` or `GIT_INDEX_FILE` — inherited from a rebase or a hook
  shell — can no longer redirect the worker's commits into the user's own
  repository, and the context manifest records which variables (names
  only, never values) reached the worker.
- **`git`, `aval` and `amont` each have one home.** They are now ports the
  crate owns (`workspace::Git`, `context::DecisionResolver`,
  `verify::HookInventory`) with a single production implementation each
  and a fake for tests, so the `ls-tree` that fingerprints a read hint no
  longer bypasses the `GIT_*` scrubbing the rest of the crate does, and a
  run can be tested without any of the three installed.
- **Probes are bounded, cancellable and asked once.** `claude --version`,
  `claude --help`, `aval resolve` and `amont list` run under a timeout and
  the run's cancel flag instead of blocking forever, and the harness is
  probed once per process rather than twice per dispatch.
- **The baseline cache key names the toolchain that produces the verdict.**
  It used to hash relais, aval, amont and Claude Code — none of which
  decides whether `cargo test` passes — so after a `rustup update` a real
  regression came back as "it failed at the base too". The key now carries
  each program the profile runs, its resolved path and reported version,
  plus the machine's OS and architecture; a program that cannot be
  versioned refuses caching for that profile, with the reason in the
  receipt.
- **`.relais/` is recognised when `relais.toml` sits below the git root.**
  `git status` prints paths relative to the git root, so with the policy in
  `crates/relais` the contract the run was written for was reported as the
  user's uncommitted work and refused the run it described.
- **Protected configuration is protected at any depth.** `src/CLAUDE.md`,
  `src/.claude/settings.json` and a nested `AGENTS.md`, `.relais/`,
  `relais.toml`, `amont.conf`, `.adr.yaml` or `.gitignore` are refused
  inside an ordinary `src/**` scope, as the root ones already were —
  Claude Code loads the nested files just the same. `.forgejo/workflows/`,
  `.gitea/workflows/` and `.gitlab-ci.yml` join `.github/workflows/`.
- **Manifests and lockfiles count wherever they live.** A monorepo
  candidate editing `apps/web/package.json`, `services/api/go.mod` or a
  nested `pyproject.toml`, `Makefile`, `justfile` or lockfile now needs a
  decision from the user, instead of being accepted because the list was
  anchored to the repository root.
- **A verification-input pattern that will not compile blocks the run.**
  It used to be dropped silently, leaving the input it was written to
  protect unguarded, while a write scope with the same mistake was
  refused. The error names the pattern. A verification command declaring
  `timeout_seconds = 0` is likewise refused instead of quietly becoming a
  one-second check.
- **amont's inventory is read in the verification worktree.** It was read
  in the user's mutable checkout, so the receipt could bind a candidate to
  an inventory of a different tree; the stage is now an explicit
  `Local`/`Pushed` rather than a bare `true`/`false` at the call site.
- **The Claude binary is resolved to an absolute path.** A relative
  `RELAIS_CLAUDE_BIN` is refused, and a PATH hit is canonicalised, so the
  binary that was probed is the binary that runs — the launch's working
  directory is the worker's worktree, which could otherwise resolve a
  repository-committed `node_modules/.bin/claude`.
- **A read hint that names nothing is a preflight problem.** It used to
  produce no fingerprints and no word about it; the run now blocks with
  `read_hint_unresolvable` naming each hint, and a hint whose listing hits
  the fingerprint cap is flagged as truncated instead of having a sentence
  written into a fingerprint's path field.
- **A verification worktree that cannot be released says so.** The runner
  releases it and reports what git said, with `Drop` as the last resort
  rather than the only path; both git results used to be discarded.

### Learning and routing

- **A run that is still running is no longer a training failure.** The
  dataset labelled every state it did not name explicitly as "the tier
  failed", so runs that were merely prepared, running, verifying,
  repairing or escalating — and runs whose budget ran out before the
  reasoning was ever tested — taught the learner that their tier does not
  work. Only an accepted or failed run is a reasoning outcome now;
  everything else is excluded with the reason printed by
  `relais dataset build`, and every lifecycle state is answered for by
  name, so a new one cannot fall into the negative class by default.
- **`relais dataset build` fails loudly instead of building nothing.** A
  ledger that could not be read — a busy database, a permissions problem
  — produced an empty dataset, exit 0 and the advice to "collect outcomes
  first". Each read now says which run and which query failed, and the
  command exits non-zero. A run with no recorded contract, state,
  transition or dispatch intent is still an exclusion, because absence is
  not failure: what changed is that the two are told apart. A run whose
  dispatch never named a model is excluded rather than credited to an
  empty profile.
- **The evaluator measures the route the router would actually take.** It
  used to choose among every trained tier with no floor, no risk rules
  and no check that policy configures a model there, and to compare the
  result against a "baseline" that pooled research and implementation
  records regardless of each task's own floor. Eligibility and selection
  are now the router's own functions, applied per record to the routing
  floor that record was dispatched under — which the dataset records, so
  datasets must be rebuilt (`relais dataset build`) before training.
- **Promotion needs enough evidence to be evidence.** One supported test
  record could pass the quality gate and the abstention rate was computed
  and never used. Promotion now also requires a minimum number of
  held-out records observed at the tier the artifact selects
  (`routing.min_supported_test_records`, 20 by default) and an abstention
  rate at or below `routing.max_abstention_rate` (0.5), both settable in
  `machine.toml`. An artifact whose solver did not converge, or whose
  calibration temperature came out anti-predictive, fails the gates and
  says so instead of being quietly floored to a weak positive. The report
  prints both fit reports, the temperature and the supported-record
  count, and names every gate that did not hold.
- **`relais promote` verifies the evidence rather than believing it.** The
  evaluation report now carries the artifact id, the dataset fingerprint
  and its schema version, and promotion checks all three and RECOMPUTES
  the verdict from the report's own numbers — a stored `gates_passed`
  edited to `true` no longer promotes anything. "Evaluated" is a type only
  the registry can build, so nothing can promote an id and a hopeful blob.
- **A model swap starts with no evidence.** Coverage was keyed by tier, so
  changing the model, effort or harness behind a tier inherited the old
  profile's acceptance record. Artifacts now carry the profile identities
  training observed per tier, and inference abstains for a tier whose
  current identity is not among them, naming it. Artifacts trained before
  this release are refused by version; retrain.
- **An unreadable artifact says so.** A registry pointer that could not be
  read was treated as "nothing is promoted": inference reported a
  schema-incompatible artifact as an absent one, and promotion overwrote
  the rollback pointer, so one `rollback` went two artifacts back. Only a
  missing pointer is an absence now, the rollback pointer is written
  through the same atomic temp-and-rename as the active one, and
  inference's abstention carries the reason.
- **`relais train` exits with a code that says which way it failed** — no
  training records (14), no tier with enough coverage (15), a solver that
  diverged (16), and "no dataset has been built yet" is 14 too rather than
  the invalid-invocation 2 it used to share with a malformed command line
  — instead of a single stringly error. The solver's
  convergence test no longer chases a shrinking loss, so a fit that has
  stopped making material progress is recognized as converged rather than
  burning its whole iteration budget.
- **A risk rule with no paths no longer governs every task.** An empty
  `paths` list was compared against the declared scope as the empty
  pattern, which a `**` scope matches — so a malformed rule raised the
  floor of exactly the broadest tasks. Policy validation already refuses
  such a rule; routing no longer honours one either.
- **`relais report` counts states, not strings.** A run's status is parsed
  into the lifecycle state it names (an unknown one is a corrupt-row
  error, not a silently uncounted run), and the runs awaiting a person —
  `needs_review`, `needs_decision`, `interrupted` — are now what the field
  documents.

### CLI, doctor, install and release

- **Exit codes are one documented table, and the ones a caller must tell
  apart are different numbers.** `2` used to mean "a human must decide",
  "a human must review", "your contract is invalid" and "no such run" all
  at once; `4` covered a failed task, a spent budget and an interrupted
  run; `1` meant seven unrelated things and was documented nowhere. There
  is now a single exhaustive function over a `CliOutcome` enum, printed in
  `crates/relais/src/main.rs` and in README.md: `1` is relais's own
  machinery failing and says nothing about the task, `2` is an invalid
  invocation, `5` a spent ceiling, `6` an interrupted run, `8`/`9` the two
  kinds of "a human has to look", `10` an unknown run, `11` a resume
  refused because a worker may still be running and `12` a resume that
  reconciled one, and `13` a `--write` that could not carry out part of
  its plan. **Scripts that branch on relais's exit status need updating:**
  `needs_decision` moved from 2 to 8, `needs_review` from 2 to 9,
  `budget_exhausted` from 4 to 5, `interrupted` from 4 to 6 and
  `cancelled` from 4 to 7.
- **`install --claude --write` tells you when it could not apply
  something.** A file that changed between the preview and the write was
  skipped in silence, and the command printed `applied 0 change(s)` and
  exited 0 — the one case where a person needed to look. It now names
  every action it could not carry out and exits 13. The scope and the
  preview/apply decision are a value the module owns and tests, including
  a user-level install against an injected home directory.
- **Every owned file relais writes is replaced atomically.** An install or
  an update used to truncate the file and write over it, so a full disk or
  a kill in the middle destroyed the user's own text around the block and
  left a file relais would then refuse to touch for ever. Writes now go to
  a temporary sibling, are fsynced and renamed into place, so a failed
  write leaves the previous file exactly as it was. Uninstall re-reads and
  re-judges a block before removing it, instead of trusting a preview
  taken minutes earlier, and a dangling symlink is reported as somebody
  else's file rather than written through.
- **The installers refuse a download they cannot verify.** A missing
  `SHA256SUMS`, or a machine with no sha256 tool, printed a warning and
  installed the binary anyway — under a comment saying checksums are not
  optional. Both `install.sh` and `install.ps1` now stop, and
  `RELAIS_SKIP_CHECKSUM=1` is the explicit way to accept an unverified
  binary. `install.ps1` also fails when the archive held no `relais.exe`,
  instead of printing the "here is what to run next" epilogue having
  installed nothing.
- **`coordinator status --json` is a JSON document in every state.** With
  no daemon running it printed an English sentence on stdout, exited 0 and
  discarded the client's error, so a caller could not tell "nothing is
  running" from a parse failure. The output is now
  `{"coordinator":"absent","socket":…,"cause":…}`, `"serving"` with the
  snapshot, or `"version_skew"` with both protocol versions.
- **`relais doctor` no longer reports an unreadable ledger as a pass.** A
  ledger that opened but could not say which schema it carried printed
  `✓ ok` and exited 0. It is a `✗` now, with the error text. Finding
  levels are an enum rather than a string beside a `bool` that disagreed
  with it, so the mark a line prints and the exit code always agree — the
  JSON report drops the redundant `ok` field and keeps `level`.
- **`relais plan` blocks when it cannot read the working tree.** A failing
  `git status` was treated as a clean tree and the plan went ahead; `run`
  has blocked on exactly that since v0.1.3.
- **Resume's reconciliation is a tested function.** Eighty lines of policy
  in `main.rs` became `resume::reconcile`, pure and injected with the
  liveness probe, with a test per row: a live worker refuses, a recorded
  PID that is gone is provably dead, a dispatch with no PID recorded is
  unknown unless the coordinator still holds a seat for the run, and
  "unknown" is never folded together with "dead" or retried.
- **A deleted working directory is a diagnosed exit, not a panic.**
  Tearing down a task worktree under a running relais made
  `current_dir()` panic with a backtrace; it is a typed error now, as the
  unset-`HOME` case already was — and `paths::home_dir()` no longer exits
  the process from inside the library, so `doctor` can report it.
- **`make check` proves all four gates.** There is an `audit` target
  (`cargo audit`, installing the tool if it is missing, or skipped with
  `AUDIT_SKIP_OK=1`), `make msrv` now FAILS when the pinned toolchain is
  absent instead of exiting 0 on a skip (`MSRV_SKIP_OK=1` opts out), and
  CI's msrv job reads `rust-version` from `Cargo.toml` rather than
  restating it. CI's audit job runs `make audit`.
- **No release publishes untested code.** CI never runs on a tag, and the
  release workflow had no job that ran the suite — so a tag on an
  unmerged or amended commit built and published binaries nothing had
  tested. `publish` now needs a `test` job that runs `cargo test` on the
  tagged commit.
- **relais reads the fleet decision corpus it asks workers to consult.**
  `[integrations] aval = "required"` was satisfied by the binary being on
  PATH and nothing else: there was no `.adr.yaml`, no vendored pack and no
  `[[architecture.mapping]]`, so every run in this repository resolved
  zero decisions. The corpus is vendored at `.adr/packs/decisions.pack`,
  `relais.toml` maps `crates/**` to the code paradigm and the two code
  canons and the workflows to the CI and release decisions, and an
  `amont.conf` gate runs `aval check` at commit.

### Tests and documentation

- **`relais doctor` tells a harness that would not answer from one that is
  not installed.** A capability probe that failed — the binary gone
  mid-probe, a timeout, a non-zero exit, an empty answer — was reported as
  `claude --version did not answer`, the same line a missing CLI produced,
  and a launch blocked on it said no more. The probe now carries its
  failure, so `doctor` and a blocked launch both name which of the four it
  was and which flag was being asked about.
- **A check inventory that could not be read says why.** `amont list`
  failing to run, exiting non-zero, or printing something that is not an
  `amont-list-v1` envelope all became the same silent "no inventory"; the
  gate failed closed either way, but the gap line read
  `<check>: inventory unavailable` with nothing to act on. Each gap now
  carries the reason, and an inventory that could not be read is reported
  even when the profile names no check of its own — a run must never read
  "no inventory" as "nothing to enforce".
- **`relais plan` and the coordinator say when they fall back.** A learned
  registry that would not open silently disabled learned routing, an
  unreadable ledger let the coordinator start adopting no live dispatch,
  and `plan` printed no harness identity without saying whether the
  harness was absent or merely unresponsive. All three now print one line
  naming the cause before falling back.
- **A corrupt dispatch-intent row is a corrupt row.** `first_dispatch_intent`
  read a column that is not JSON as "there is no intent", so
  `relais dataset build` excluded the run for "no dispatch intent naming a
  model" and the real fault was never named.
- **Release scenarios that need no worker run on Windows too.** The
  integration suite was `#![cfg(unix)]` in one piece because the fake
  `claude` it drives is a `sh` script — so `init`, `install`/`uninstall`,
  `doctor`, a `plan` blocked on a missing trust grant, `coordinator
  status` with no daemon and the exit-code table were proved on one of the
  two platforms the release builds for, which is how the Windows PATH
  lookup shipped broken. Those six scenarios are now
  `crates/relais/tests/portable_scenarios.rs`, with no shell and no fake
  worker anywhere; the seven that drive a worker stay unix-only.
- **The architecture gate checks three properties, not two.**
  `scripts/check-module-cycles.py` already refused a module cycle and an
  impure `policy`; it now also refuses ambient state (`std::fs`,
  `std::process`, `std::env`) in `contract`, `route`, `money`, `ids`,
  `lifecycle` and `resume`, and refuses `libc::` or `windows_sys::`
  anywhere but `procs.rs` — tests included, since a test that spells an
  errno itself is a second copy of the table. `ipc`'s own `umask` guard
  and `EMFILE` table moved into `procs` behind `narrow_umask`,
  `peer_uid(&UnixStream)` and `out_of_descriptors`. `make lint` and CI run
  it, as before.
- **Property tests for the invariants examples cannot cover.**
  `rng::shuffle` is a permutation for any seed and length and is a
  function of the seed alone; `contract::scope::globs_overlap` is
  symmetric and reflexive and `**` overlaps everything; `MicroUsd`
  addition and subtraction saturate and never wrap and a remaining budget
  is never negative; `ids::canonical_json_hash` is invariant under key
  reordering at any nesting depth and separates different documents;
  every `lifecycle::State` and `Reason` round-trips through `as_str` and
  `parse` while an unknown spelling is refused; and `route::eligible_tiers`
  never offers a tier below the floor its kind implies.
- **The test suite no longer waits on a guess.** The signal-escalation
  test slept 200 ms twice and hoped the child's `TERM` trap was installed
  in between; the child now writes a readiness file and the test polls,
  bounded, for it and for each state after the signal. The candidate
  identity test slept 1.1 s to cross a clock second; it asserts the fixed
  author and committer stamp instead, which is the thing that actually
  makes identity independent of time. One `#[cfg(test)] test_support`
  module owns the temp-directory rule — unique per process AND per call,
  pre-cleaned — for the seventeen places that each wrote their own.
- **The session-id test cannot be weakened by the developer's shell.**
  `session_id` read `RELAIS_SESSION_ID` and `CLAUDE_SESSION_ID` from the
  ambient environment, so the test asserted the fallback only when
  neither happened to be set. The lookup is injected the way
  `paths::resolve_home` is, and every branch is asserted unconditionally.
- **`relais plan` names a blocker once.** `Blocked::explain` lists every
  blocker with its code on stdout, and `plan` then repeated the whole
  list on stderr — so a plan blocked by one thing reported it twice.
- **The review this release came out of is in the repository.**
  `docs/REVIEW-2026-09-21.md` carries every finding against `f231b7f`,
  with a status column naming the pull request that fixed each one or the
  reason it was kept, and a scorecard re-measured after v0.2.0.

## v0.1.6

### Fixed

- **`relais.toml` is found from anywhere inside the repository.** `plan`,
  `run`, `doctor`, `init` and project-level `install` read the policy of
  the nearest ancestor holding one, stopping at the repository root (the
  nearest `.git`, a directory or a worktree's file). Before, only the
  exact cwd was tried, so a Claude Code session started in a parent
  folder, or a shell sitting in `crates/`, was told to `relais init`
  a policy the repository already had. A nested repository never
  inherits the policy of the one containing it; a directory outside any
  repository is refused by name. `init` writes at the repository root,
  never in a subdirectory where a policy would govern nothing.
- **The `/relais` skill says where to stand.** Its first step is now the
  repository (or task worktree) root as cwd for every command, so a
  session run from a workspace folder that holds many repositories
  routes to the right one instead of failing on the folder itself.
  `relais install --claude --write` updates the installed skill.

## v0.1.5

### Fixed

- **The installed skill and agents are readable by Claude Code.** The
  ownership marker was written as an HTML comment above the YAML
  frontmatter, and Claude Code reads frontmatter only when `---` is the
  first line — so the whole comment became the skill's description and
  the agents had no name. The marker now sits under the opener as a YAML
  comment (`# relais:begin <sha>`); the end marker stays an HTML comment.
  `relais install --claude --write` migrates a file installed with the
  old layout as an ordinary update, and uninstall removes a wholly-owned
  file instead of leaving a `---` stub.
- **The `/relais` skill's own contract no longer refuses the run it
  describes.** The skill writes `.relais/task.json` in the repository,
  and `plan`/`run` refused the tree as dirty because of it. `.relais/` is
  relais's own scratch: never part of a candidate (the worktree is created
  from the base SHA) and never counted as uncommitted work.

## v0.1.4

### Added

- **Write leases reach the runner** (SPEC §23). Every candidate-writing
  dispatch takes the exclusive write lease on its worktree after
  admission and before its process exists, and gives it back when the
  process has ended; the reviewer and the planner, which only read, take
  none. A worktree somebody else is writing refuses the launch outright,
  naming the holder. Before a candidate is snapshotted, and before the
  scheduler verifies an integrated candidate, the runner waits for the
  relevant worktrees' holders to be gone — a wait that happened is a
  transition on the run, and a holder still there at the run's deadline
  ends the run `interrupted` with nothing snapshotted from a tree in
  motion. The three operations travel the coordinator socket, so the
  guarantee holds across tabs; `relais coordinator status` lists the
  leases in force.

## v0.1.3

The rest of the audit: issues #6–#10 closed, five pull requests
(#15–#19), each merged after green checks on Linux, macOS and Windows.

### Changed

- **The acceptance boundary is tighter** (#19). Task worktrees live
  under `<state>/worktrees/<run>/`, not beside the run's receipt, so a
  worker with Bash cannot write `../receipt.json`; verification trees
  are under `<state>/verify/` and release themselves. The tool deny
  floor also covers `git -C`/`-c`/`--git-dir`, `sh|bash|zsh|dash -c`,
  `env git` and `eval` — a floor, not a sandbox. A candidate that edits
  the verification profile's own inputs (manifests, lockfiles, the
  commands' programs, listed `inputs`) ends `needs_decision`; edits to
  the test tree still go to review. Un-waived amont bypasses and
  downgrades are verification gaps (`amont_waivers` on a profile waives
  named checks); a profile with no `amont_checks` takes the inventory's
  in-force blocking checks. A failing `git status` blocks instead of
  proceeding. The reviewer is the strongest tier that did not write the
  candidate. Every git command relais spawns drops `GIT_DIR`,
  `GIT_WORK_TREE`, `GIT_INDEX_FILE` and friends; candidate commits are
  held by `refs/relais/candidates/<run>/<n>` so `git gc` cannot drop
  them; an accepted run's worktree is released once the patch and the
  ref exist, and kept — with both SHAs on the record — if its tree
  moved after the snapshot.
- **The coordinator survives its own failures** (#18). Election holds
  an OS lock (`flock`, `LockFile`) for the daemon's lifetime, so a
  recycled PID after a SIGKILL cannot wedge every `relais run`. A lease
  with nothing bound for three grace periods is reclaimed; ledger rows
  with no PID are the runner's to reconcile, not seats. A cancelled
  dispatch is acknowledged by the runner and freed at once; reconcile
  signals once, escalates to a hard kill after a grace period, then
  stops. EPERM on liveness means alive. `Bind` refuses a dead PID. A
  finished dispatch id is remembered (4096 of them) and refused on
  repeat; over-admission from resumed parents is capped. Twelve threads
  now race the real socket in a test, and write leases exist in the
  state machine (runner wiring is the follow-up).
- **The learner tells the truth about what it knows** (#15). Artifacts
  whose weights disagree with the feature schema's dimension are
  rejected. A task family straddling the temporal cutoff goes to the
  later split, never to train. Calibration bins are measured on held-out
  data. The cost model abstains to its cohort mean outside the range it
  was fitted on and has no $485 ceiling; the cohort is the contract's
  real kind. The seed seeds a stochastic warm-up. A `**` contract is no
  longer "covered" by a `docs/**` recipe.
- **Install upgrades, ledger errors, prompts as data** (#16). An
  installed block is "unchanged" when it hashes to what its marker
  recorded, so a new template upgrades it and uninstall removes it; an
  update splices the block in place; a reordered marker pair is
  reported, not a panic. Stored states and receipts that do not parse
  are errors, a ledger written by a newer relais is refused by name, and
  no CLI command aborts on a ledger error. Every externally-sourced
  string in a prompt sits in a labelled, fenced data block; a planner
  package objective must be one line.
- **No dead configuration** (#17). `per_day_micros` is enforced across
  runs on the UTC day. `[trials]` says it is not implemented when
  enabled. `[context] budget_bytes` is repository policy, hashed, and
  counts the whole package the worker receives. `doctor` respects
  `[integrations]` modes, names the directories in effect, flags
  environment overrides, and reports whether the harness has a turn
  ceiling (recorded in the manifest). `HOME` unset is an error, not a
  panic. The reviewer is spend-gated. Three new release scenarios: a
  wall-clock-killed worker resumes without a second launch; a worker
  editing `relais.toml` ends `needs_decision`; a file written after the
  result is not in the candidate.

## v0.1.2

### Fixed

- **Unknown usage is unknown, not zero.** A dispatch whose harness reported
  no cost was stored as `0` and summed into a figure that read as money,
  with only a completeness label to say otherwise. The ledger's
  `cost_micros` is nullable since schema v3 (the table is rebuilt on first
  open, rows preserved, and every row whose completeness already said
  `unknown` gets the NULL its zero stood for); unknown usage is left out of
  every sum; and every cost line — `run`, `status`, `explain`, `report` —
  reads `unknown (no usage was reported)` or `at least $x (unknown: …)`
  instead of a number. A session with subagents is recorded `inclusive`,
  and the ledger's dedup of inclusive parents is documented as ready for a
  managed nested dispatch that does not exist yet.

## v0.1.1

### Added

- **Windows.** The coordinator's endpoint on Windows is a loopback TCP
  port and a 32-byte nonce written to the same file a Unix socket would
  occupy; a connection that does not present the nonce is dropped before
  a byte of its request is read, and the file's ACL under the user's
  profile is the permission restriction SPEC §23 asks for. Process
  liveness, termination and parentage go through process handles; a
  worker tree is killed with `taskkill /T`. The release ships an
  `x86_64-pc-windows-msvc` zip again and `install/install.ps1` is back.
  Election, the stale-endpoint probe and cleanup are unchanged: they
  see one path and one listener on every platform.

## v0.1.0

The first release: the companion described in `docs/SPEC.md`, usable on a
repository today, with the audit that made it so.

### Added

- **The runner, the machine and the coordinator.** A task contract is
  frozen and hashed, routed by risk floors and a conservative baseline
  (the learned router abstains until it has evidence), executed in an
  owned worktree by a `claude -p` worker, verified against an immutable
  candidate commit, and receipted. The §9 lifecycle is one pure function
  with a test per row. Dispatch goes through a per-user coordinator that
  reserves seats and budget before any process exists.
- **`relais install --claude`**, preview-first, for the `/relais` skill and
  the namespaced agent definitions.
- **The learning loop**: dataset build, train, evaluate, promote — owned,
  local, and pinned per run.
- **Prebuilt binaries** for Linux (glibc and musl, x86_64 and aarch64)
  and macOS (Intel and Apple silicon), with checksums, and
  `install/install.sh` to fetch them verified. (No Windows in this
  release; 0.1.1 adds it.)

### Fixed, before anyone upgraded

The audit in `docs/AUDIT-2026-09-20.md`, run against Claude Code 2.1.278,
found and this release closes: the adapter probing flags the CLI does not
have (`--budget`, `--max-turns`), permission denials read as a worker's
choice, a candidate identity that changed every second, scope judged on the
live tree instead of the snapshot, one protected prefix unlocking all of
them, and a coordinator that idle-exited under a run that was merely
verifying. What remains open is issues #5–#10.

### Not in this release

No crates.io or npm package: `relais` is a working name whose availability
has not been checked. No homebrew formula until the tap is seeded.
