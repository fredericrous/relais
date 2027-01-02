---
id: work-programme-tickets
code:
  - crates/greenlift-programme/src/programme/
  - crates/greenlift-view/src/*.rs
  - crates/greenlift-map/src/
  - crates/greenlift/src/cli/programme.rs
  - crates/greenlift/src/cli/programme/
  - crates/greenlift/src/cli/outcome.rs
  - crates/greenlift/src/cli/orchestrator.rs
  - crates/greenlift/src/cli/orchestrator/
  - crates/greenlift/src/cli/ctx.rs
  - crates/greenlift/src/shared_state/switch.rs
  - crates/greenlift/src/hook/resume.rs
  - claude-plugin/hooks/programme.ts
  - claude-plugin/hooks/map.ts
  - claude-plugin/hooks/register.ts
  - claude-plugin/hooks/store.ts
  - claude-plugin/README.md
  - crates/greenlift/src/cli/mod.rs
  - claude-plugin/skills/programme/
  - crates/greenlift/tests/programme_claims.rs
  - crates/greenlift-core/src/procs/session_kill.rs
---
# Work the tickets of a programme map

## Scenarios

### cli:greenlift programme list

**Trigger.** A person lists the programme maps under a root.
**Outcome.** The programme maps under the root are listed.

### cli:greenlift programme frontier

**Trigger.** A person lists the open tickets whose blockers are closed.
**Outcome.** The open tickets whose blockers are closed, and whose `waits_on` releases the cache holds as met, are listed; each ticket still waiting on a release is named on stderr with its condition and when it was last checked.

### cli:greenlift programme waits refresh

**Trigger.** A person, or a drive pass, reads the forge for the `waits_on` conditions of the open tickets.
**Outcome.** Each condition's answer (met, unmet with the latest release, or unknown with its reason) is cached for the standings to read; a ticket becomes ready once its release exists, and an unreachable forge leaves it waiting.

### cli:greenlift programme show

**Trigger.** A person reads the destination, counts and blocked tickets of a programme.
**Outcome.** The destination, counts and blocked tickets are shown.

### cli:greenlift programme graph

**Trigger.** A person opens a programme's ticket graph.
**Outcome.** The tickets are drawn by dependency depth in nodes as wide as the pane allows, each child on its blocker's row, with the worked ones in view and the tickets that link to nothing in columns of their own after the last depth; the live viewer hides closed work far from open tickets, centres the graph and has a cursor whose ticket a detail panel names in full, and `--once` draws every ticket.

### cli:greenlift programme check

**Trigger.** A person asks for every problem in a map and its tickets.
**Outcome.** Every problem in the map and its tickets is reported with its file and line.

### cli:greenlift programme claim

**Trigger.** A session takes a ticket as work.
**Outcome.** The ticket is recorded as held by the session. A claim refused by the tick or a pause names a relais state directory that was not migrated, when one stands beside the default greenlift one, and the command that previews the migration.

### cli:greenlift programme release

**Trigger.** A session deletes its claim on a ticket.
**Outcome.** The session's claim on the ticket is deleted.

### cli:greenlift programme session

**Trigger.** A caller asks which ticket a session holds and the standings of its programme.
**Outcome.** The session's ticket and its programme's standings are shown.

### cli:greenlift programme next

**Trigger.** A caller asks for the next ticket to hand off to.
**Outcome.** The next ticket to hand off to is named.

### cli:greenlift programme launch

**Trigger.** A driver starts a ticket it claimed as an independent session and waits for its report.
**Outcome.** The ticket's claim passes to a new session working the ticket, and its report line is printed when it ends. A launch refused by the tick names a relais state directory that was not migrated, as `claim` does. A ticket branch this host holds behind origin is brought up to origin's tip first, keeping any old tip of its own in `refs/set-aside/`. A Ctrl-C or SIGTERM after the claim moves and before the session starts is said at once, ends the launch after the current step with exit 130 or 143, and releases the claim. A release that fails there, or after a launcher that cannot spawn, keeps the session's launch record, so a later drive pass frees the claim, and the launch says the release could not be confirmed and prints the `programme release … --session <session>` command.

### cli:greenlift programme launches

**Trigger.** A driver lists the sessions started on a programme's tickets and what each is now.
**Outcome.** Each ticket's newest launched session is listed with its state, and with prune the finished launch records are deleted.

### cli:greenlift programme wait

**Trigger.** A driver waits for a session another driver started on a ticket.
**Outcome.** The session's report line is printed when it ends, and a claim it still holds is released.

### cli:greenlift programme holders

**Trigger.** A person or agent asks who holds what: which session or node holds each seat, ticket, intent, event or decision grant, at which epoch, renewed when.
**Outcome.** The shared state's own list and this node's claim files are merged into one row per hold, with its source; when the shared state cannot give the whole list the view says it is local only and why, and still exits 0.

### cli:greenlift programme watch

**Trigger.** A driver asks which sessions holding a programme's claims are alive, silent, dead or ended, or what fills the host.
**Outcome.** Each session is shown with its state, a launched one that still runs with no claim is marked `ticket closed` or `no claim`, and on request a dead session's claims are freed.

### cli:greenlift programme capacity

**Trigger.** A driver asks how many ready tickets it may start now.
**Outcome.** The number of tickets it may start is printed, from one count of the host: the slot cap plus a headroom, less the live ticket sessions of every programme, and 0 while the load is over its limit.

### cli:greenlift programme drive

**Trigger.** The tick, or a person, runs one pass of the drive loop over a programme or every eligible one.
**Outcome.** The ready tickets of every map stand in one order, the first ones the host has places for are claimed and started as sessions, and each new session report gets one model run that folds it into the map. While relais state is not migrated the pass is refused with exit 3 and writes nothing.

### cli:greenlift programme rearm

**Trigger.** A person asks for a programme's given-up drive events, or every programme's with `--all`, to be started again, optionally narrowed with `--from`, `--to` or `--ticket`, or only listed with `--dry-run`.
**Outcome.** Each given-up event in range goes back to pending with its attempts and free runs reset, under the programme's drive lock, and is printed; the next pass handles it like a new event. With `--held --ticket <id>` the person instead releases a ticket a held or ended event names: the release is recorded under the drive lock and the next pass starts the ticket once it is due and no judgement run of it is at work. With `--rerun --ticket <id>` the person instead has a held event judged again: the event is marked under the drive lock and the next pass with a free run starts one more model run for it; a paused map, a live claim and an event that is not held are refused.

### cli:greenlift programme tick

**Trigger.** The scheduled job fires on the host.
**Outcome.** Dead sessions are freed or resumed, root sessions are judged, every eligible programme is driven one pass, and the pager runs. While relais state is not migrated the whole tick is refused with exit 3 and writes nothing, except that an oversized launchd log is emptied.

### cli:greenlift programme reap

**Trigger.** The tick's drive pass, its hourly sweep, or a person runs it for one programme or every one, optionally with `--dry-run`.
**Outcome.** The worktree of each closed ticket with no session at work is removed when its work is on origin, its tree is clean and no process is inside it, and each one kept is printed with the reason; nothing is removed when a probe cannot answer. SIGINT or SIGTERM ends a read under way, keeps what was not judged and exits 130 or 143; a removal under way is finished first.

### cli:greenlift programme repos

**Trigger.** A person asks which repositories greenlift keeps on this machine, or to bring a removed one back with `repos clone <name>`.
**Outcome.** Each repository is printed as present, removed or missing, with its origin, its programmes and its last clone failure; a clone puts the checkout back at its path with its saved config, or says why it could not.

### cli:greenlift programme notify

**Trigger.** The tick, or a person, asks for what nothing else can settle to be paged, and for the day's digest.
**Outcome.** Each new held ticket, given-up session, background session's wait its run could not settle, or tripped kill switch is posted at once, and yesterday's digest is posted once a day.

### cli:greenlift orchestrator

**Trigger.** A person stops the orchestrator's unattended starts, or lifts the stop.
**Outcome.** While stopped, no tick-driven session starts or resumes; once lifted, the tick starts them again.

### hook:greenlift hook SessionStart

**Trigger.** A session starts empty and is told the ready tickets, or continues and its claims are refreshed.
**Outcome.** The session is told the ready tickets, or its claims are refreshed.

### hook:greenlift hook SessionEnd

**Trigger.** A session ends and its claims are handed off or dropped.
**Outcome.** The session's claims are handed off or dropped.

### plugin:session.start

**Trigger.** A session starts and the plugin reads the programme the session holds.
**Outcome.** The session's programme view is loaded.

### plugin:session.end

**Trigger.** A session ends and its programme view is dropped.
**Outcome.** The session's programme view is dropped.

### plugin:classic.SessionStart

**Trigger.** A session continues after clear, resume or fork and its programme is read again.
**Outcome.** The programme view is read again.

### plugin:tool.call Bash|edit tools

**Trigger.** A Bash command names a programme command and the view is read again.
**Outcome.** The programme view is read again.

### plugin:ui.render Pane

**Trigger.** Claude Code draws the pane and the programme window is drawn in it.
**Outcome.** The programme window is drawn in the pane.

### cli:greenlift programme new-ticket

**Trigger.** A session files a ticket in a programme map.
**Outcome.** A word-pair id is reserved on the forge, the ticket file is written, and its id and path are printed.

### cli:greenlift programme file-inbox

**Trigger.** A session files the repository's inbox lines as tickets.
**Outcome.** Each line becomes a committed ticket on one pushed branch with one pull request, a filed line leaves the inbox only after its commit exists, and a line that cannot be filed stays with its reason.

### cli:greenlift programme rename-ticket

**Trigger.** A session renumbers a ticket whose id collides or was never allocated.
**Outcome.** The ticket gets a fresh reserved id, its file moves, and every `blocked_by`, map mention and plan `ticket:` key naming it is rewritten.

### cli:greenlift programme ids

**Trigger.** A person lists the ids reserved for a programme.
**Outcome.** Each reserved id is listed with its stem, date, session and state.

### bare-pair-resolved

**Trigger.** A person names a ticket by its two words alone in a ticket command.
**Outcome.** The command acts on the one ticket whose stem starts with those words.

### forge-unreachable

**Trigger.** A session files a ticket while the forge cannot be reached.
**Outcome.** Nothing is written, no id is printed, and the command to put the line in the inbox is shown.

## Rules

- The holders view writes nothing and lists only live holds: a released or expired hold, and a claim of a session with an `ended/` tombstone, is absent.
- Only open tickets whose blockers are closed, and that no branch or claim holds, are on the frontier.
- A ticket a session claims is not offered to another session while the claim holds; a claim lapses unless refreshed.
- A claim or a release waits for the programme's claim lock while other claims are being written, for up to 20 s, and says so once on stderr after 2 s; when no claim gets written for 2 s it exits 1 with `stayed held for` and the command to retry. The hooks wait 30 ms at most.
- A written repository name (a ticket's `repos`, a pause's `until`) means the checkout directory of that name, else the only checkout whose `origin` has it (a renamed checkout); `frontier` prints that directory, and a pause whose name means no checkout stays held.
- Origins are read through git. A checkout whose origin cannot be read is named by `check` when some name stays unresolved, and a pause stays held rather than trust a match by origin beside it. A git that could not be run or did not finish fails the command that needs the name (`check`, `frontier`, the claim, the drive pass); the written name is then never used as a directory.
- Each checkout's origin is read once per command to resolve names, however many names resolve through it, and those reads share one 30 s wall in sum (the busy time of the reads). Past the wall no further read starts and a name that needed one fails closed, as a timeout does: a `held_on` cause stays held and the pass goes on, while a ticket's `repos` name fails that map's pass, as in the rule above. The pass names each checkout it could not read to its `claim`, `launch` and `capacity` commands, which start no origin read there to resolve a name: a name that needs one fails closed at once with `not read: the drive pass could not read this origin`. So does the shared identity of a checkout whose read timed out; the identity of a checkout only left unread is still read.
- A drive over every map reads the origins for its list of repositories through the same wall and answers as its name reads, as many checkouts at once as the gate's origin ceiling (64, less where the open-file limit allows fewer, the git limit where that is higher), so a hung checkout is asked once per pass and holds no other read back while fewer than that many hang; a checkout the list could not read keeps the entry it has.
- `drive` prints one line on stderr, never on stdout, on every way out when origin reads were cut: `greenlift: origin reads stopped at their 30 s wall in sum; timed out: <checkouts>; not read: <checkouts>; others may be unread too, and renamed checkouts there are not matched. To see why (Ctrl-C if it hangs), run: git --git-dir=<checkout>/.git remote get-url origin`; a group with no checkout is left out of the line, and no line is printed when no read was cut. Each list names at most three checkouts, then `and <n> more`.
- Three messages about origin reads (that `drive` line, the error of a read the spent wall refused, with its `git failed in <checkout>:` prefix, and the refusal of a checkout the drive pass could not read) print each control character of a checkout path they name escaped (`\n`, `\u{1b}`) and every other character as it is (bytes that are not UTF-8 print as the replacement character), so each stays on one line. They offer no command for a path that cannot be copied (a control character, or not UTF-8): the command is for the first checkout in path order whose path can be copied, among the timed-out ones, or among the not-read ones when none timed out, and a message with no such path ends without one. A refusal of a checkout that itself timed out offers only that checkout's command, and an offered command quotes its path for the shell. The error of the read that itself timed out escapes the path in its `git failed in <checkout>:` prefix, prints git's stderr as it is and offers no command.
- Releasing a claim deletes it, and only the session that holds it can release it.
- Under a task grant the holders view lists the task's row and this node's claim file as one hold.
- A cleared session's claims are handed off or dropped, never left held.
- A claim of the calling session's own is also recorded in greenbelay's owner store when greenbelay is installed; nothing greenbelay answers changes the claim's exit status.
- A launched ticket session holds the ticket's claim, and keeps it when the launcher stops waiting.
- From the claim's move to the session's start, no signal and no repeat of it leaves the claim with a session that never ran; a set-aside under way is finished first.
- After the hand-over, a launch stopped by a signal or by a launcher that cannot spawn, whose release of the session's claim fails, keeps the session's launch record if one was written.
- A release of a claim waits for a busy claim lock even with a signal pending.
- The launch brief tells a ticket session that, when the ticket changes code or config, the first commit is the plan `docs/plans/<date>-<slug>.md` with the ticket's filled `ticket: <repo>:<slug>/<id>` key in its front matter, and that the push guards recognise the ticket only by it; the brief test `the_brief_names_the_ticket_both_sessions_and_the_last_line` asserts that sentence and that no key is left unfilled.
- A waited-on session's report is printed with its exit status once the status is written, for a bounded time; a report left without a status, because the session ended without one or still ran at the bound, is said to be unchecked; a session with no detaching shell to write a status (a remote session, a non-Unix host) is not waited on and nothing is said for it.
- A waiting `greenlift programme launch` records the session's last tool call as the launch record's `heartbeat` (`tool`, `at`) whenever it changes and prints `greenlift: still running: …[; last: <tool>, <m> min ago]` on stderr; `greenlift programme launches` reads the heartbeat live from the transcript for a detached session, and from the record for a pod actor.
- The plugin reads `greenlift programme launches <slug> --json --no-fetch` after a `launch`, `launches`, `wait` or `drive` command and at session start, clear, resume and fork, and the pane draws at most 4 launch rows, running ones first, with clock times; rows change only on those events.
- A launch on a paused map starts nothing and releases only the driver's own claim on the ticket.
- A dead session's claims are freed only on request, as its SessionEnd would.
- The check lists every problem in a map and its tickets, each with its file.
- The check reports a map whose `## Handoff` section appears twice (the damage a `merge=union` rebase leaves), on the second heading's line.
- `greenlift programme merge-map <O> <A> <B> <P> [<L> <S> <X> <Y>]` is the merge driver for `docs/programmes/*/map.md`: it runs `git merge-file` first and keeps git's clean result, merges `## Decisions so far` and `## Handoff` entry by entry where git would stop, refuses (exit 1, markers in `%A`, one reason per line on stderr) any shape it cannot decide, including a section of more than 2,000 entries, and exits 70 on an internal error leaving `%A` untouched; each run appends a `map_merge` line to the events journal.
- `greenlift install --git` prints the three `merge.programme-map.*` keys as `git config` commands and the `docs/programmes/*/map.md merge=programme-map` line, and ends with `re-run with --write to apply`; `--write` sets the keys in the clone's common config (rewriting a stale value) and adds the line to the work tree's `.gitattributes`, keeping unrelated content and an explicit opt-out (`merge=text`, `merge`, `-merge` or `!merge`).
- `greenlift programme claim` and the drive pass, before launching a ticket, write a missing or stale driver key (config only) when `.gitattributes` names `merge=programme-map`: silent when current, one stderr line when written, three retries with backoff on `config.lock` and then a warning naming `greenlift install --git --write`; the exit code never changes.
- Charting a programme (the `programme` skill's commit step) and the drive's fold brief run `greenlift install --git --write` in the map's repository before a map change is committed, and include any `.gitattributes` change in that commit; a repository adopts the driver the next time its maps are charted or folded.
- `greenlift doctor` reports the driver as present, stale (with the other path) or missing, with the config scope that supplies it, whether git supports `%S %X %Y`, and the fix command; `greenlift programme check` notes once on stderr a repository whose maps lack the attributes line, never for an explicit `merge=text` opt-out, with the exit code unchanged.
- The check warns, and its exit code is unchanged, when an open dated ticket's `## Look at` names a path under `/tmp` and holds no filled `Before-count:` line.
- The check refuses a `model_floor` other than haiku, sonnet or opus, and a `budget_downshift` other than never, on the line that sets it.
- A map may name its goals, non-goals and stop conditions by id in an optional `## Goal anchor`; the check reports an item without an id, a repeated id and an anchor with no goal, each on its line, and a map without the anchor checks as before.
- On a map with a goal anchor, the check refuses an open ticket that serves no goal, and any ticket whose `serves` names an id the anchor lacks or a non-goal or stop condition; a ticket carrying `serves` on a map without the anchor is refused.
- On a map with a goal anchor, a closure's fold ends with a `drift: serves|widens|contradicts` line; each fold answer is read once, a `contradicts` is appended as `drift_contradicts` and paged, and a fold with no drift line as `drift_missing`. When no pause is on the map, the drive starts no ticket until a pass sees any `pause`, which releases the hold; a pass skipped for a pause still reads the fold answers.
- Every run of one `done` event works on the branch `prog/<slug>/<id>-<session8>-fold`, takes up the pull request and worktree an earlier run left there, and is given what the earlier runs answered, so one fold opens no second pull request.
- A fold ends with a `left:` line (`none`, or `filed <ids|-> ; hitl <ids|->`) after any drift line; every leftover is done, filed as a ticket, decided or held as a hitl ticket, and no brief addresses a list to the person. A fold briefed with the rule, not answering `HELD wait`, with no readable `left:` line is recorded as `left_missing` (listed as unchecked, never paged); each hitl id it names is recorded as `left_hitl` and listed in the digest.
- A ticket session's plan copies the goals its ticket serves and its `invariant`, and its plan and implementation reviews judge each step against them.
- A session started empty is told the ready tickets.
- A programme map that does not follow the layout is reported, never silently read.
- The check reports a word-pair id that was never allocated (no reservation ref, or a ref recording another stem), a numbered ticket added after the allocator, and refs that were not fetched (`unverified`); in the CLI these stay warnings and leave the exit code alone; `scripts/check-programmes.sh`, run by the `programmes` CI job, fails on them (exit 2, or 23 when the refs were not fetched).
- A drive pass starts nothing while the orchestrator is stopped, the map is not approved or standing, or its pause holds; a pass already running on the programme is not doubled.
- A drive pass, and a reap over every programme, go on when a ticket worktree they read is removed under them: they use what the main checkout resolves. A copy still on disk that cannot be read is said and fails that programme.
- `drive --all` starts at most the slot cap plus a headroom (2 unless `GREENLIFT_DRIVE_SESSION_HEADROOM` or machine.toml `[drive] session_headroom` says otherwise) ticket sessions on the host, counted over every programme; a launched session counts while its process runs, claim or not.
- A ready ticket starts in a cluster actor when machine.toml has a `[drive.cluster.<repo>]` launcher for the map's repository, the ticket names no other repository and has no `place = "mac"`, no cluster start of it failed that UTC day, and `[resources] cluster_seats` leaves a seat; else on the host. A full or loaded host and a spent worktree budget stop host starts only (ADR-0025).
- A session launched into a cluster actor is in no host count: not the session cap, not `greenlift slots`, not the worktree budget. The seats in use are the larger of the actors listed and the cluster launches still live, and they are listed at most once a drive, only for an eligible ready ticket.
- A cluster launcher that exits 75 started no actor: the launch reads `ended`, `no actor started: <last stderr line>`, makes no event, keeps its claim until the pass starts the ticket on the host, and is said once with one `cluster_start_failed` line in `events.jsonl`. Any other exit is an ordinary end.
- An actor's `HELD fork-pr …: <PR>` is shipped by the pass with `greengate ship <n> --wait 0`, one pull request a pass, only when the forge says its head is the configured `fork`'s `prog/<slug>/<id>`; merged, it is one `DONE <PR>` closure run, whether or not the ticket reads closed. A refused one (`not shipped <id>: <why>`), or one still waiting 2 hours after it was first asked, is a held event that names why. A signal waits for a ship under way.
- `launch --cluster` run by hand takes a free cluster seat and no host place; with none, or with no `cluster_seats`, it starts nothing, exits 3 and says why (`cluster_full`).
- `relaunch`, and any other `launch` run by hand, take one of those same places before they start a session, waiting up to 60 s for another drive's walk; with none they start nothing, exit 3 and say `host_full`, `load_high` or `starts_busy` (ADR-0024).
- `launch` run by hand, and `relaunch`, wait up to 60 s, the time spent cloning not counted, for a repository a removal or another start holds, and say so on stderr; still held, they start nothing, exit 1 and print a `next:` retry. A pause, an approval that hands the map to the tick, a closed ticket or a kill switch set during that wait, or during the wait for a place, starts nothing. The drive tries once and skips the ticket.
- An event run refused a host place ends `HELD wait: no host place`; the next pass releases its ticket once, and the drive starts it when a place is free, with no further model run, no backoff and no page.
- A drive starts nothing while the load is over its limit: the one that shuts the host slots while a slot is held, and a full pool's while none is. `events.jsonl` gets one `load_shut` with the load and its limit per episode, and one `load_open` when it ends.
- A drive gives each free place to the first ready ticket of one order across the maps: resumed from its branch, bumped, factory lane or repair of a red main, approved map, standing map; within a tier dated ones first, then the one ready longest.
- A queued bump stays after its ticket is launched. It leaves the queue once a launch made after the bump has worked: a `DONE` or `HELD` report, a session alive 5 minutes that left an exit status, or a cluster launch that started an actor (`ticket_bump_spent`). A launch that did none of these keeps the bump (`ticket_bump_kept`, `bump kept <id>` in `pass.log`) and the ticket starts again, at most twice, before it is judged as any ended launch. A launch the network cut off, one with an unmerged `prog/` branch, a released one and one whose ticket the map keeps back follow their own rules (the kept-back one is judged at once) and keep the bump.
- A `lane` of `"factory"` or `"normal"` is read from a ticket, else from its map; the check refuses any other value, and a bad one on a map leaves its approval standing.
- Two drives never start tickets at once: the second starts nothing and says so.
- The claim, the launch and the release of a start each end at 5 minutes. A launch cut there keeps its claim and its place when the claim had moved to its session; else the claim is released.
- A map left with ready tickets says why they wait. When they wait for different reasons, the pass summary names each distinct reason with its count (`3 ready, 1 waits: <reason>; 2 wait: <reason>`); one reason for all keeps the shape `3 ready, <reason>`.
- A ticket with an unmet `waits_on`, from the cache alone, is started by no route: not from the frontier, a retry, a `rearm --held` release or a parked branch, and a `relaunch` or hand `launch` starts nothing, says each condition and gives its claim back; a ticket only waiting tickets block is said to sit behind one, and a map whose open tickets all wait starts no drained run.
- A ready bumped ticket that a drive pass does not start has a recorded reason: one of `start_failed`, `map_failed`, `stopped`, `interrupted`, `worktree_budget`, `load_high`, `host_full`, `capacity_unread`, `starts_busy`, `drift`, `scope`, `event_runs`, `main_red`, `disk_low` or `other`. It is said as `bump waits <id>: <why>` in the map's `pass.log` at each pass (a dry run prints it and writes nothing), and as one `ticket_bump_waiting` line in `events.jsonl` per bump and reason, except `disk_low`. The start order does not change. A blocked, held, running or not-yet-due bump, or one with an unmet `waits_on`, gets none, except under the disk floor, where the pass has not read which are ready and every queued bump whose ticket no session runs gets `disk_low`.
- A bumped ticket the worktree budget has refused for 6 hours, with no pass in between finding room or finding it not waiting and no gap over 1 hour between two judgements, writes `ticket_bump_stuck` once per bump, and the notifier pages it with `greenlift programme reap --all --dry-run`.
- `greenlift programme bumps` puts a `waits:` line under a ready row, at most 80 columns: `orchestrator stopped`, the map's pause or the due date, read live; else the last pass's reason; or, when no judgement of the last 10 minutes exists, how long no pass has judged it. A bump that became ready after the last pass, a stop lifted since that pass and a wait file that cannot be read each say so, and that the next pass settles it. JSON rows carry the same as `waits`.
- A wait file that cannot be written or read is a warning, never a failed pass, and a directory that cannot be written appends no bump event.
- A drive pass gives each new session report, unless it is refused after a takeover (`share-state-between-nodes`), one model run, a small model for a closure and a larger one for a hold or an end with no report that needs judgement, or a drained map; judgement runs (every kind but a closure) at most 3 a pass and 60 a programme in 24 hours, closure runs at most 6 a pass and 200 in 24 hours, each counted over its own kind, and an event whose run fails is started at most 3 times in all.
- Event model runs also have one host-wide limit, the ticket sessions' number (slot cap plus headroom) counted apart from them, and none starts while the load is over its limit; one held back stays pending with no attempt spent, the pass says how many and why, and an ended or held event is given its place before any closure.
- A drive pass runs a programme's events in the order ended, held, drained, relay and waiting, then closure; while an ended or held event is left without a run (over its cap, with no place on the host, or in network or disk backoff), the pass launches no new ticket of that programme and says so once when a ticket was ready.
- A drive pass turns an open ticket whose `prog/<slug>/<id>` branch has had no commit or launch for over 24 hours, with no live claim, no session, no event of its own launch and no `held:` Handoff, into one `ended` event per branch head (`stranded:<id>:<head>`), briefed to close it when the branch is already merged into the default branch; the same head never makes a second event, and the frontier does not relaunch the ticket unless the person released it. A ticket this node takes over from another, or whose shared row records a start that never ran on a branch that is not merged, makes no such event (`share-state-between-nodes`).
- Events queued during a stop are released a few at a time: each pass starts model runs only for the places free under the host's event-run cap, and an event left waiting keeps its attempts for a later pass.
- A drive pass says an event's `over the run cap` line once per event and day, not on every pass.
- A drive tells the event run of a `HELD` whose reason names a preview to relaunch the ticket, not hold it, once per ticket, when the ticket's branch exists and no plan on it names the ticket (a preview is never a hold reason, ADR-0098), unless the report shows a secret, `sudo` or a physical step; a retry of the same event keeps that, while a preview `HELD` whose branch has a plan naming the ticket, or whose branch cannot be read, gets the ordinary held-event run as before, and so does a later preview `HELD` of the same ticket.
- A launch brief for a ticket whose branch exists and carries no plan naming the ticket tells the session, when the ticket changes code or config, to add the plan as the next commit before any push and then land, and that a push-preview refusal is never a hold reason (ADR-0098); a brief for a branch that has such a plan, or none yet, does not say it.
- The tick drives every eligible programme even when its watch failed.
- A drive run that fails with a connection error (`ECONNREFUSED`, `ENOTFOUND`, `EAI_AGAIN`, `ENETUNREACH`, `EHOSTUNREACH`, "Connection refused") spends no attempt and no part of the daily cap, and is retried once the API gate's probe answers (after 600 s with the gate `off`); each event has 24 such free runs, after which a failure counts as an attempt, until `rearm` resets them. A programme's first one of a UTC day writes a `network_down` line, which the notifier pages.
- After a Mac ticket session or an event run ends on a connection error, a drive starts no Mac ticket session and no local event run until a DNS and TCP probe answers, waiting 60 s doubled per failed probe up to 600 s, jittered; `GREENLIFT_API_PROBE=off` disables it.
- A ticket whose newest Mac launch ended on a connection error makes no `ended` event and is started again in the `salvage` tier, first within it; the 25th such launch in a row is judged by an `ended` event.
- A ticket whose newest Mac launch ended without `DONE`, a `HELD`, a crash or a spent run budget alike, and which has an unmerged `prog/<slug>/<id>` branch, makes no event and is started again in the `salvage` tier, on its branch, at the next pass with a free place. That happens once: a second counted hold is judged by an event run. A `HELD` that names the person, sudo, a secret, a physical step, a wait, a rework or a preview, a bare `HELD`, a size handoff, a cluster actor's end, a merged or missing branch (unless a queued bump restarts the ticket, above), and a ticket the map keeps back are judged too. The first pass that does so says `salvage <id>: …` and appends one `ticket_salvaged` line, and each pass decides again until the ticket starts.
- A launch's brief names the result file of the ticket's newest earlier launch on this host that left a final answer, and carries the last 4000 characters of that answer, with control characters removed and known secret shapes redacted; it tells the session to continue from an unmerged `prog/<slug>/<id>` branch, to finish the ticket's own steps, and to read the whole file when the answer was cut or held a private key. A cluster launch's brief carries none.
- `rearm` skips a programme whose drive lock is busy and does the others.
- `rearm` refuses a slug that names no programme, or more than one.
- A ticket released with `rearm --held` is started by the next pass that finds it due and no judgement run of it at work, from the frontier or on its parked branch, at most once per release: one whose `due` is later keeps its release until that date, the launches that ended before the release no longer keep it out, a `DONE` launch is still folded, the release is cleared once a launch of the ticket started (a failed launch keeps it), and a closed ticket's release is dropped.
- A held event re-armed with `rearm --rerun` gets one more judgement run from the next pass with a free run, and is held again if that run ends held; a `held:` Handoff the first run wrote does not keep a stranded event from it; a mark whose event is no longer listed, or whose ticket is not open, is dropped and the pass says so.
- Every `ticket_held` line carries a one-line reason with known secret shapes replaced, and a class the digest counts.
- A ticket whose launches ended held or without a report, or whose drive launches failed to start (one count each pass, reason `launch failed: <why>`), 3 times in all is bounced: a drive pass or event run starts nothing for it (`relaunch` and `launch` exit 8), and one `ticket_bounced` page per bounce lists the holds and the command that lifts it. A `HELD wait:` report, a size handoff (last line `safe to /clear; next: …`, no `HELD` line) a ticket held on an open `held_on` cause, and a launch that was refused (no place, the kill switch, a paused map) or interrupted do not count.
- `rearm --held` or `--rerun` forgives a ticket's recorded holds, so the count restarts and a later bounce pages again.
- A `relaunch` that claimed its ticket and could not launch it gives that claim back and prints `launch_failed`; the event run that asked ends `HELD wait` and is run again by the tick.
- A background session with no ticket that died mid-turn is resumed at once, after 1 minute and after 5 minutes, then given up once with a command to resume it by hand.
- A resume that exits non-zero is logged as failed once, by a later tick, with the command to resume it by hand; a driver closed by SIGTERM or SIGHUP is not resumed.
- A session attached to a terminal is never resumed or restarted by the tick; it is only listed.
- A stalled clear-relay prompt gets one fresh session, unless the session it was meant for, or the one its `/clear` left behind (the log's `successor`), is attached to a terminal and alive; a log of a version this greenlift does not read gets none, and the tick says so once. A background session waiting on a question gets one model run to answer it.
- A held ticket or a given-up session is paged at most once per subject and UTC day, and each kill-switch trip and each held wait once; the digest covers the previous UTC day and is posted once, from 08:00 local time.
- The webhook address is read only from an owner-only file and never appears in an argument, a log line or output; with no file, nothing is posted.
- Stopping the orchestrator leaves running sessions and their claims alone, and pages still go out.
- The daily budget is graded: at 70% a warning is logged, at 85% new ticket sessions start on a cheaper model with a capped escalation, at 95% the driver and event runs move to the cheaper model too, and at 100% the orchestrator stops only when the spend is billed.
- Where nodes share a primary, `greenlift orchestrator stop` on one stops them all, `start` on one starts them all, and the daily ceiling is judged on their summed spend; a node that cannot reach the primary starts nothing.
- On notional spend (a subscription), the step in force is the higher of a rolling 5-hour window, which falls as spend rolls off, and the week's pace, which only rises within a day.
- Where nodes share a primary, a launch whose hand-over has no answer within its deadline starts nothing, withdraws what the hand-over may have written so that no row names the session, and says so in one warning; when the withdrawal fails or has no answer, the warning says the row may still name the session.
- Where nodes share a primary, a daily ceiling raised on one node lets every node that had downshifted fall back, at its next tick, to the step its spend earns against the new figure; on notional spend only a raise for today counts, and the 5-hour window's step still holds.
- A ticket or map with `model_floor = "opus"` or `budget_downshift = "never"` keeps its sessions off the cheaper model a budget step would move them to, and each step held back is logged.
- A ticket session stopped by the budget cap is held, and relaunched once after the next UTC midnight.
- A closed ticket's `prog/<slug>/<id>` worktree is removed only when its tree is clean, its HEAD (or its squash-merged content) is on `origin/<base>`, no process has its working directory inside it and the fetch answered; a probe that cannot answer keeps it, and `--force` is never used.
- Below the free-space floor (`GREENLIFT_DISK_FLOOR_GIB`, 15 GiB by default) a drive pass claims and launches nothing and runs no event model run, the tick resumes no session, and one `disk_low` page goes out per episode.
- About once an hour (every 10 minutes while the disk is low) the tick reaps every programme's closed tickets and starts the worktree sweep detached, once at a time.
- The tick's reap report goes to `<state>/orchestrator/reap.log`, headed by its time and exit status: each kept worktree with its reason, or a line for a reap that failed. An empty clean pass writes nothing; at 256 KiB the log moves to `reap.log.1`.
- A drive pass starts at most `(free - floor) / footprint - in_flight` tickets of one repository. The footprint is the largest of the last 5 measured ticket worktrees of that repository; a measure under a quarter of the largest one of the last 30 days (a session that ended before its install) is not kept. `in_flight` counts its running launches across every map. With no footprint recorded, the budget is off.
- One drive walk judges each repository's budget once, from the newest free-space reading among that repository's maps, and counts every start on the Mac against it, whichever map makes it. A repository that refuses a ticket takes no further one on the Mac in that walk.
- A ticket whose `repos` leave out the map's own repository is charged to the repositories it names: each one's budget gates it, the map's does not, and its launch record's `charged` keys count it in their `in_flight` and not the map's. A full named repository holds that ticket alone with `skipped <id>: worktree budget (<repo> allows 0)`. A named repository with no checkout or footprint leaves the ticket charged to the map.
- A pass that the worktree budget caps publishes only the demand it can run to `greenlift programme capacity`. It says `worktree budget: …` with its numbers. It appends one `worktree_budget` event per episode.
- A ticket worktree is measured once, when its session ends, and again at its reap. A worktree whose dependencies were given back, and not reinstalled since, is never measured as a footprint.
- A held ticket gives back its ignored `node_modules`, `target` and `.venv` directories a day after its session ended, and keeps its worktree. This happens only when its tree is clean, no process is inside it, and its HEAD equals `origin/prog/<slug>/<id>`. A symlinked or tracked directory is kept.
- A ticket session pushes its branch before it reports `HELD`. `ticket_held` records whether the branch was on origin, and an unpushed hold prints the push command.
- At most every 10 minutes the tick starts `greenlift programme stranded` detached (log `<state>/orchestrator/stranded.log`). For each branch whose owner the board reads as gone, it takes one step a pass: pushes unpushed commits, opens a PR for a pushed branch, reruns only-cancelled checks once, rebases a green branch behind its base and lands it on its own branch (a `prog/` branch only where nodes share no primary), or merges a green PR that holds its base and has a review on record or changes docs only. It never commits another session's files, deletes a remote branch or closes a PR.
- The stranded pass finishes one green PR of a repository at a time, from its rebase to its merge, in its turn of the merge line (`refs/merge-turn/<base>`, when the repository has one); every other green PR waits (`left for a later pass: finishing #<n>`). The PR in flight gives its place up when it turns red, is held, is gone, waits 2 h for its checks on one head, waits 3 h for its turn or its merge, has a step refused or failed, or needs a rebase under the free-space floor. A merge line that cannot be read is reported with exit 1 and passed by.
- Where nodes share a primary, the stranded pass never rebases or force-pushes a `prog/` branch: one behind its base needs a session, which merges the base into it.
- A `prog/` branch whose latest session here was fenced, or whose ticket's row names another node's session (`share-state-between-nodes`), is another holder's: the stranded pass leaves it alone, and one it cannot judge waits for a later pass. The pass names on stderr, with `--quiet` too, each launch record it skipped (`greenlift: stranded: skipped launch record <path>: <cause>; …`, once a pass whatever the number of repositories) and a fence marker it could not read (`greenlift: stranded: fence marker not read: <path>: <cause>; …`).
- The stranded pass rebases, reruns and hands to a session no PR whose changes another open PR to the default branch holds (class `contained`), unless that PR is a draft, held, a fork's or waits for a `merge-after:`.
- Uncommitted files, a `held:` line in the PR body or the ticket's Handoff, a `held_on` entry whose ticket does not read closed, or several `merge-after:` PRs hold the branch: one `stranded_held` event and one page per branch, head and reason.
- A ticket with `held_on = ["<repo>:<slug>/<id>"]` stands held while that ticket does not read closed on its origin, and is ready on the next pass after it closes, with no edit to the held ticket; an unreadable one keeps the hold and says why.
- A hold past its review-by day (`held_until`, else 7 days after the commit that changed the hold line), or one whose reason starts `person:`, stands as needing a decision, not ready, even over an unclaimed `prog/` branch. `frontier` and `show` say so with the file to edit, and the drive pages it once per ticket and date (`hold_review`) with its reason and each repository's unmerged branch work.
- A red, conflicting or unreviewed branch needs a session: a ticket branch's `ended` event comes at once, any other branch makes one `finish` model run in its map (else `follow-ups`), one live per map, taken before a new ticket starts; over the daily cap it waits and holds no launch.
- A `finish` run starts only when the branch's owner, asked of `greenbelay board`, the session records and the ticket claim when its place is reserved and again before the start, is gone. A live or unknown owner leaves the event pending, takes no place, spends no attempt and is said once a day with the session or the cause. The run claims the branch with `greenbelay owner claim` before any work and ends `HELD wait` when it cannot.
- A live or unknown owner's branch is listed and never touched; a hand run that writes needs `--yes`, and `--dry-run --json` lists every branch's class with no lock and no write but the pull request cache.
- The stranded pass says on stderr, `--quiet` or not, why a read failed, never on stdout. A repository whose maps, fetch, board or pull request list cannot be read is `greenlift: stranded: <repo>: <cause>` (a note of the map listing is `greenlift: <note>`); a claim store that cannot be read is the same line, once per distinct error, and so is a programme whose launch records cannot be read, once. What `greengate ci wait` or `gh pr view` answered for a branch's checks, and a `merge-after:` pull request that could not be read, is `greenlift: stranded: <repo> <branch>: <cause>`, each distinct line once per branch, above the line of that branch's failed step or unread fact when it has one. A `ci wait` that exits 11 says its cause and one that exits 75 says nothing; both leave the branch waiting for its checks, which is no failure of the pass. When a signal or the stop file comes while a repository is being probed, neither its failure nor its branches' causes are said. One cause, the `shared state unread` line that says the `prog/` branches wait for a later pass, is dropped by `--quiet`, as the progress lines are.
- Each failure line of the stranded pass is followed by a `next:` line with the command that shows the failure: `git -C <dir> fetch origin --prune` for a fetch (`--no-prune --no-auto-maintenance` instead of `--prune` under `--dry-run`), `(cd <dir> && GREENBELAY_PLAN_ROOT=<dir> greenbelay board --since 14d --json)` for the board, the read the pass made, `gh pr list` for a failed `gh` read of the repository, `git worktree list` for the worktree sweep, the merge script's own `next:` or a `git ls-remote` of its ref for a merge line, the pass's own dry run for anything else of the repository; for a branch its pull request (`gh pr view <url>`, the bare URL off GitHub), else its `git log`; for a branch whose event could not be appended, the dry run. A claim store's error, a launch records' error, a skipped launch record, an unread fence marker and a note of the map listing have no `next:`. A `ci wait` cause gives `(cd <dir> && greengate ci wait --pr <n> --wait 0)` once: as the failure's `next:` when it is the checks that could not be read, else under its cause. A `merge-after:` cause that `gh pr view` gave has its own `gh pr view <n> --repo <owner>/<name> --json state` under it; any other cause has no `next:` of its own.
- On Forgejo the stranded pass keeps closed and merged pull requests in `<state>/orchestrator/stranded-pulls/<host>/<owner>/<name>.json`, a dry run too, and asks the forge for the open ones and those updated since. When the list then holds another number of pull requests than the server counts, or a pull request has no update time, it reads every page. A cache it cannot read, parse or write, and a count that differs, fail nothing and are said, `--quiet` or not, as `greenlift: stranded: <repo>: pull request cache <path>: <cause>; <what follows>`, with no `next:`.
- A programme note, an error `programme reap` prints about a map or a repository, and the tick's error about a failed `reap --all`, can span lines (a path, git's stderr, an error's cause), and every line of it starts with its whole head; blank lines are dropped and a bare carriage return ends a line. The heads are `greenlift: reap <slug>: ` for a `reap` map note, for a map that does not load or is skipped and for a worktree footprint that cannot be recorded, `greenlift: <repo>: ` for a repository whose maps `reap` cannot list, `greenlift: reap --all failed: ` for the tick's failed `reap --all`, `greenlift: stranded: <repo>: ` for a `stranded` pulls-cache note, `greenlift: reclaim: ` for a reclaim report note, and `greenlift: ` for `claim`'s plan-holder notes and for the notes about a map from the commands that list maps (`list`, `next`, `stranded`, `reap`, `waits refresh`) or resolve one.
- The head of a `programme reap` map note (`greenlift: reap <slug>: `), of a `programme stranded` pulls-cache note (`greenlift: stranded: <repo>: `) and of the `reap` repository error (`greenlift: <repo>: `) prints each control character of the directory name it holds escaped (`\n`, `\u{1b}`), so every line of the note starts with the whole head.
- Each line of such a note prints the other control characters it holds escaped (`\t`, `\u{1b}`), so a path, git's stderr or an error's cause cannot send a raw escape sequence to the terminal.
- Every line the drive pass prints through its line helpers (the drive and map lines and their warnings, a map slug in the head included) shows each control character escaped (`\t`, `\u{1b}`); a text built elsewhere with no `greenlift: ` head stays one line, escaped, its newlines shown as `\n`.
- The path in `greenlift: reap: could not clear the attempt on <path>: <cause>` and in the give-back's `could not delete <path>: <cause>` and `could not move <path> aside: <cause>` prints each control character escaped (`\n`, `\r`, `\u{1b}`); a path without one prints as it is.
- With stderr a closed pipe (`2>&1 | head`), `programme stranded` and `programme reclaim` keep their own exit status and print the same stdout: only their stderr lines are lost, the stranded pulls-cache note included. The lines of the reclaim that a tick, or a clone that needs room, runs itself, the reclaim report notes included, are lost the same way and do not end it. So are the lines of `programme tick`, `drive`, `watch`, `notify` and `check` and of `greenlift orchestrator`: a tick runs its later steps, and each command keeps its own exit status and stdout. A line these say once (the day's budget warnings, the absent webhook file, a line the kill switch holds, a root session's unrunnable, relay-version or capped line, a refused report, a lost lease) and lose this way is not counted as said: the next run with stderr read says it, then is quiet. The lines after a session was stopped, had already ended or was not this user's to signal are not said again.
- Every line of a warning or note of `programme capacity`, and of the same warnings when a drive pass prints them (the event-place count, an unreadable want record), starts with `greenlift: warning: ` or `greenlift: `, whichever heads its first line, once; blank lines are dropped. The error of a `programme capacity` that fails is not split. The lines `programme launch` and `relaunch` print while they ask for a host place are headed the same way.
- Every `greenlift: stranded:` line that names a repository, branch or slug, other than a pulls-cache note, is escaped whole, cause included, so it stays one line; so are the `programme reap` lines `launches <slug> …` and `greenlift: <dir>: too many open files; skipped` for the name they hold. A stranded `next:` line that escaping changed ends with `  # escaped, not runnable as pasted`.
- A drive pass of `follow-ups` that asks which maps are driven says on stderr, as `greenlift: follow-ups: <cause>`, the maps it could not list or read, with the error; the branches of a map it cannot read wait, and when not every map could be listed every other map's do. After a cut or a signal it says none of these lines.
- An error that ends a command (`greenlift: <error>`, and the same error when a `--protocol` channel cannot open) prints every control character escaped (`\u{1b}`, `\r`) but tab and line breaks, which are its layout: `\r\n` counts as one break and later lines get no head. A closed stderr loses the line and leaves the exit status as it was.
- Every line of `greenlift: reclaim failed: <cause>` starts with that whole head, with its control characters escaped; blank lines are dropped and a bare carriage return ends a line.

- A ticket id is handed out only once its create-only reservation ref `refs/programmes/ids/<slug>/<pair>` was accepted by the forge; a taken pair is redrawn, any other refusal exits 1 without a redraw.
- Under the free-space floor the tick removes an idle checkout only when origin has all its commits, it holds no uncommitted, unpushed or stashed work, no ignored file that cannot be rebuilt (such as `.env`), and no driven programme with work left; a probe that cannot answer keeps it.
- A removed repository is cloned back before a ticket that names it is claimed, and when its programmes may have work again. A clone that fails holds only the tickets that need it.
- A reservation ref is never deleted, so an id is never handed out again, also after it expires.
- A forge that cannot be reached makes `new-ticket` exit 23 and write nothing; it never falls back to an unproven id.
- A bare pair that names no ticket, or several, exits 24 and lists what it found.
- A rename never re-points an existing ref and never changes a remote branch or pull request.
- The git reads a map's drive pass makes in its own process share one wall, 300 s of the time at least one of them runs (`GREENLIFT_DRIVE_READS_WALL_SECS`, 1 to 86400; a bad value is named on stderr and 300 s is used). A read past it is cut and starts no further git: the pass fails with `programme git reads: timed out after <n> s (cut at <read>)` on stderr and `failed:` in `pass.log`, `drive` exits 1, and the next map runs. A read cut in a later step takes that step's answer for a git failure, except that a cut stranded read makes no event and a cut pass is never drained; the pass fails once it has settled, and its line says the pass ran to its end.
- The git reads that order a `drive --all` round share that wall too, each repository getting at most a third of it or what the round has left. A repository cut there, and the repositories never started once the round's wall is spent, are each one `cannot drive` line saying `timed out after <n> s of git reads ordering the round` and what was not read; the maps already read still run and `drive` exits 1.
- When main is red and git does not say whether a repair ticket exists (a timeout, a cut, an unexpected exit status), or `gh pr list` does not say whether a repair pull request exists (it fails, outlives its wall with its output, or prints unparsable JSON), the pass files no repair, keeps the tickets held back, says `repair not filed (<error>); the next pass looks again` on stderr and in `pass.log` (ending with `; check: gh pr list ...` when `gh` is what failed), and asks again on the next pass.
- A SIGINT or SIGTERM to `programme tick` or `drive` ends at once the pass's own git reads (its launches and frontier are read in its process) and the read probe under way (`capacity`, and the hourly reap's `launches`), and the command exits 130 or 143. A read a signal stopped is never read as git's answer: a map cut while being prepared is `skipped: interrupted`, not failed, a round cut while it lists its maps drives none, the watch signalled while it judges claimed sessions starts on no further one and resumes no root session after, the watch signalled while it resumes root sessions resumes no further one, starts no relay or wait run after and leaves the herdr panes unswept, and a cut reap is `interrupted` in `reap.log`. A claim, launch or release under way finishes first, and nothing more is started; one still waiting for a busy claim lock gives up once it has waited 2 s. A signal also ends a live pass's reads of origin and of the forge (the ship step's, the reaps' `fetch`, the `ls-remote` that proves a push, and the stranded pass's), and the step waits for the next pass with no failure recorded: `ship of <id> deferred to the next pass: interrupted`, `push of <id> not confirmed: interrupted; the next pass checks it`, `kept <branch>: deferred to the next pass`, or a stranded branch's `left for a later pass`. A signal (or, in a tick-run pass, the stop file) that arrives after the stranded merge step's reads and before `greengate ship` starts defers the merge the same way: no ship starts and the pull request stays in flight.
- After a SIGINT or SIGTERM, `drive` and `tick` start no further fetch and still say on stderr what failed by itself: a fetch the signal did not end is `greenlift: <repo>: fetch failed (<reason>)` (unless the wait for its stderr is cut, by a second signal or 2 s after the first: it then reads as interrupted, except that a fetch already asked to stop is still reported as failed when the 2 s run out), and a list of repositories that could not be read or written is `greenlift: repositories not listed: <why>`. A fetch the signal ended is no failure: only a lock it left is named.
- A wait of 250 ms for the lock of the list of repositories is said on stderr, once for each such wait: `greenlift: the list of repositories is in use; waiting up to 2 s`.
- A greenlift command that a drive pass or a reap ends at its wall or on a signal takes its `git` processes with it: the command and its own process group are killed at once, every other process of its session (each `git` has a group of its own) is asked to end and killed 500 ms later if still there, while a ticket session it launched, which has a session of its own, keeps running. What is still running after 2 s is named by pid on the line that reports the end. On Windows the tree kill does this; on a Unix other than Linux and macOS only the command's process group is killed.

## Notes

Query programme maps, claim and release their tickets for a session, hand off after a clear, and show the session its programme. The tick drives the same lifecycle unattended (drive, watch, notify), under the orchestrator's switch and daily budget.

After, per Scenario (the source of `depends_on`):

- `cli:greenlift programme list`: -
- `cli:greenlift programme frontier`: -
- `cli:greenlift programme show`: -
- `cli:greenlift programme check`: -
- `cli:greenlift programme claim`: -
- `cli:greenlift programme release`: -
- `cli:greenlift programme session`: -
- `cli:greenlift programme next`: -
- `cli:greenlift programme launch`: -
- `cli:greenlift programme repos`: -
- `cli:greenlift programme launches`: -
- `cli:greenlift programme wait`: -
- `cli:greenlift programme holders`: -
- `cli:greenlift programme watch`: -
- `cli:greenlift programme capacity`: -
- `cli:greenlift programme drive`: -
- `cli:greenlift programme rearm`: -
- `cli:greenlift programme tick`: -
- `cli:greenlift programme notify`: -
- `cli:greenlift orchestrator`: -
- `hook:greenlift hook SessionStart`: -
- `hook:greenlift hook SessionEnd`: -
- `plugin:session.start`: -
- `plugin:session.end`: -
- `plugin:classic.SessionStart`: -
- `plugin:tool.call Bash|edit tools`: -
- `plugin:ui.render Pane`: -
- `cli:greenlift programme new-ticket`: -
- `cli:greenlift programme file-inbox`: -
- `cli:greenlift programme rename-ticket`: -
- `cli:greenlift programme ids`: -
- `bare-pair-resolved`: -
- `forge-unreachable`: -
- The graph keeps the leftmost ticket with a live session in view, and every other one that fits beside it.
- A graph holding both linked and unlinked tickets sets the unlinked ones in trailing columns and, in a frame of 9 rows or more, adds a legend line above the keys; a ready unlinked ticket never draws the window away from the chains.
- The graph counts, by state, the tickets in the columns hidden on each side.
- The live graph keeps the ticket under its cursor in view and, in a pane of 16 rows or more, names it in full in a detail panel with its blockers and the tickets it blocks; a change in the worked tickets never moves a cursor the person placed, and only `f` or five minutes without a key give it up.
- A herdr programme tab shows the programme's graph while it has a live session, and closes it with the tab.
