---
name: programme
description: Chart or resume a programme, which is work too big for one session, as a map of decision tickets in the repository. Use whenever a new project or initiative starts; when the person says it is big, too big for one session, or to plan it as a programme; and when they ask what is next on a programme, or to resume one.
---

# programme

A programme is work that needs more than one session, or that holds
decisions nobody can state as a question yet. It is charted as a **map**,
`docs/programmes/<slug>/map.md`, in the repository that owns the outcome.
Beside the map is one **ticket** file per decision. Any session resumes the
programme from the map and `greenlift programme frontier`, not from pasted
context.

Triage first:

- **Small**: describable in one sentence. Write the change, no plan.
- **Medium**: fits one session, and every decision can be stated now. Use
  plan mode.
- **Big**: more than one session, or a decision that cannot be stated yet.
  Use this skill.

## The files

`map.md` has these sections, in this order:

```markdown
+++
status = "proposed"
+++
## Destination
<what reaching the end looks like: a spec, a decision, or a change in place>
## Goal anchor
- G1: <a goal the Destination names, one line>
- N1: <a non-goal: what this programme will not build>
- S1: <a stop condition: what, once true, ends the programme>
## Notes
<domain, skills every session reads, standing preferences>
## Decisions so far
<optional, hand-written: decisions no ticket carries. `greenlift programme show` lists the closed tickets from their Resolutions>
## Handoff
<optional: where the last session left off; replaced at each boundary, never appended>
## Not yet specified
<the fog: questions you can see coming but cannot state yet>
## Out of scope
- [<ticket name>](<id>.md): <why it is past the destination>
```

The front matter's key: `status` is proposed | approved | standing |
abandoned | done; `approved = "YYYY-MM-DD"` is required for approved and
done. A map with no block is legacy and runs as approved; a present but
invalid block authorises nothing. An optional `pause = { reason = "why",
until = "YYYY-MM-DD" }` key holds the programme back: `until` is a day, or a
ticket as `<repo>:<slug>/<id>` that lifts the pause when it reads closed on
its origin (a repository that cannot be read keeps it). While it holds, no
tool lists the programme as ready, `claim` exits 8 except for a session's
refresh of its own live work claim, which exits 0, and `next --from` parks.
An optional `charter_tickets = <n>` key records the number of ticket files at
approval (it needs a greenlift that knows the key: an older one reads the map as
invalid). A drive pass on a map holding more than `2 * n` ticket files starts
nothing and appends `scope_tripwire` to `orchestrator/events.jsonl` (once per
distinct ticket count), until the person raises `charter_tickets` or pauses the
map.
An optional `lane = "factory"` key, on a map or on a ticket, starts factory
work (tooling defaults, offloading, faster test runs) ahead of other maps'
tickets. A ticket's `lane` beats its map's, and `lane = "normal"` takes a
ticket out of its map's lane. An older greenlift reads a map with the key as
invalid.

`## Goal anchor` is optional and makes the Destination checkable. Each item
is `- <id>: <text>`, the id `G<n>` (a goal), `N<n>` (a non-goal) or `S<n>`
(a stop condition); ids never change once tickets name them. A map with the
section needs a `serves = ["G1"]` on every open ticket: `greenlift programme
check` refuses an open ticket that serves no goal, a `serves` id the anchor
does not hold, and one that names an N or S id. A map without the section
checks as before, and a ticket there may not carry `serves`.

**File a ticket with `greenlift programme new-ticket <slug> --name "<name>"`.**
It reserves a two-word id (`amber-otter`) as a forge ref, writes
`docs/programmes/<slug>/<id>-<name-slug>.md` and prints `<id>` and the path.
Never pick or increment an id yourself. Exit 23 means the forge cannot be
reached and nothing was written: send the line back to the inbox and file it
at the next boundary;
`greenlift programme file-inbox` files every queued line of a repository in one
run. Every ticket command accepts the bare two words
(`greenlift programme claim <slug> amber-otter`); `greenlift programme ids <slug>`
lists the reserved ids and `greenlift programme rename-ticket <slug> <id>` gives
a ticket a fresh one. Tickets numbered before the allocator keep their names.

A ticket, `<id>.md` (the id is the file stem, for example `amber-otter-storage`, or `t03-storage` for one numbered earlier):

```markdown
+++
type = "research"        # research | prototype | grilling | task
mode = "afk"             # afk (agent alone) | hitl (needs the person outside a drive)
status = "open"          # open | closed | out-of-scope
blocked_by = ["t01-auth-model"]
waits_on = ["github-release:authelia/authelia>=v4.39.29"]  # optional: outside releases, any ticket type
repos = ["greenlift", "amont"]   # the repositories it touches; default: the map's
serves = ["G1"]          # the goals of ## Goal anchor it serves; required there
invariant = "no step needs the person"   # optional: what every step keeps true
repairs_main = true      # optional: fixes a red main; the main-red guard lets it run
held_on = ["greengate:follow-ups/f210"]   # optional: held until that ticket closes
held_until = "2026-12-24"   # optional: the day its hold is reviewed
place = "mac"            # optional: never starts in a cluster actor (it needs greenlift runs, Go or uv gates, macOS)
+++
# Which object store holds the lake
## Question
<the decision this ticket resolves>
## Look at
<afk: the files, runs or pages to read first>
## Answer looks like
<afk: the shape of a finished answer, so a run knows when it is done>
## Resolution
<when closed: the answer, and links to assets, ADRs, PRs and runs>
```

**A held ticket.** A `held: <reason>` line under the ticket's own
`## Handoff` keeps it off the frontier. When the cause is a ticket (in any
repository under the root), write `held_on = ["<repo>:<slug>/<id>"]`
instead: the ticket is ready on the pass after that ticket reads closed on
its origin, with no edit to it. Every hold is reviewed: by `held_until`, else
7 days after the commit that last changed the hold. Past that day the ticket
stands as needing a decision (renew `held_until`, lift the hold, or close it)
and is paged once with its reason and its branch's unmerged work. A reason
that starts `person:` waits on the person and is paged at once.

`blocked_by` names tickets of this map; `waits_on` names outside releases.
The one kind is `github-release:<owner>/<repo>>=<version>`, met once a
release that is neither a draft nor a prerelease is at least the version (1
to 3 numbers, after an optional `v`). `greenlift programme check` refuses a
malformed entry, and the ticket stays waiting. `frontier`, `show` and `drive`
read only a cache under the greenlift state directory: a condition with no
answer, or an unknown one (`gh` failed), keeps the ticket waiting, and a met
answer is kept for good. A drive pass reads the stale answers through `gh`
(unmet after 1 hour, unknown after 10 minutes, met never again;
`--dry-run` reads none); `greenlift programme waits refresh <dir>` (or `--all`) reads every unmet
one now (`--json` for a program).

A `task` ticket may also hold a follow-up measure that a plan schedules for
later: it carries a due date, and `greenlift programme frontier` lists dated
tickets first, soonest first, marking the overdue ones.

```markdown
+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
due = "2026-11-19"       # task tickets only; a quoted YYYY-MM-DD
+++
# Recount the settle timeouts a week after the release
## Question
<the measure to take, and what its result decides>
```

A measure that compares a before window with an after window records the
before-count in the ticket when it is charted, as a
`Before-count: <n> (<date>)` line under `## Look at` holding the number
(`- Before-count: 23 (2026-12-01)`), or names a source that outlives a
reboot (a ledger, run events, `~/.local/state`). A path under `/tmp` alone
is not enough: a reboot before the due date empties it.
`greenlift programme check` warns about an open dated ticket whose
`## Look at` names a path under `/tmp`, `/private/tmp` or `$TMPDIR` and
holds no filled `Before-count:` line.

The agent judges a measure, on request: write "the agent judges, on request"
in the ticket, never "the person judges". When the person asks for a
measure's result, run the count yourself from the ledgers and transcripts and
report the verdict with its evidence; keep each open measure's recipe in the
ticket so a session that is asked can run it cold.

Text the person reads names a ticket by its `# ` name, never by its bare
id.

## Ticket types

| Type | Mode | Resolve it with |
|---|---|---|
| research | afk | a greenlift `inspect` run or an Explore agent; several may run at once |
| prototype | hitl | a cheap artifact to react to: a mockup, a stub, a rough take. Outside a drive, the person reacts to it. In a drive, the agent runs the experiment and takes its recommendation, `decided-by: agent` (ADR-0080) |
| grilling | hitl | Outside a drive, the person answers proposal rounds (below; `work.person-decisions`, ADR-0112). In a drive, the agent takes the recommendation and records `decided-by: agent` (ADR-0080) |
| task | afk or hitl | a greenlift run, or an exact checklist for the person; it only unblocks a decision |

**Grilling rounds.** A grilling ticket is a design tree, not one question. Its
frontier is every open question whose prerequisites are settled: the questions
that can be asked now without guessing at answers not yet heard. Outside a
drive, ask the whole frontier as one proposal round (`work.person-decisions`,
ADR-0112), in text, not AskUserQuestion. A frontier question that is
reversible, has a justified recommendation and needs no taste goes under
`Decided (say a number to reopen)`, one line each. The rest, and any where you
are near 50/50, are proposals, numbered by how much the map changes if one is
rejected, biggest first. Each has a `Why not <alternative>?` line and
alternatives `a`, `b`, `c`; at most one, the one you are least sure of, is
marked `← read this one`. The first round only shows the reply guide as a
four-row table: `ok` accepts all, `3b` accepts the rest and takes 3b, `ok up
to 3` accepts 1 and 2 and leaves the rest open, and free text always works.
Answer each reply first with one line, `Read as: 1, 2 accepted; 3 → b; 2
open.` Then recompute the frontier from the answers and the still-open
proposals, and ask the next round. In a drive no question is asked: the agent
walks the same frontier and takes each recommendation. A question that depends
on one still open in this round waits for a later round. Facts come from an
agent, never from the person: a question a filesystem or tool check settles is
sent to an Explore agent, and the rest of the frontier is asked while it runs.
The grilling is done when the frontier is empty; its Resolution names each
branch and its answer. Each answer the person gave ends with `accepted` (the
proposal kept) or `chosen` (the person changed it); the Decided items, and
every answer in a drive, keep `decided-by: agent`. Outside a drive, do not act
on the decisions until the person has confirmed the shared understanding. In a
drive, the agent takes each recommendation and records it, as the per-type
list under "The ticket protocol" says.

A ticket resolves a decision, not a deliverable. The build happens
afterwards, as ordinary plans. When the answer is a lasting decision for
every repository, record it as an ADR, and link the ADR from the
Resolution.

## Chart a new programme

1. **Name the destination.** Draft the Destination in one or two lines and
   show it to the person, who edits it or says `ok`. It is agreed with the
   person, never written for them alone: a reply that changes it is read
   back before it is written. Charting writes `status = "proposed"` in the
   map's front matter. Done when it is written in `map.md`.
2. **Map the frontier, breadth first.** List the open decisions across the
   whole space before going deep on any one. If no fog shows up AND the
   work fits one session, stop and say "medium tier: use plan mode".
   Multi-session work with every decision clear still gets a map. Done when
   each decision is a ticket or a line under Not yet specified.
3. **Write the files.** File each ticket with `greenlift programme new-ticket
   <slug> --name "<name>"` (exit 23: put the line back in the inbox). Make a question a ticket when you can state it
   precisely now, even if it is blocked; otherwise it is fog. An afk
   ticket requires `## Look at` and `## Answer looks like`; `check` warns
   on an open afk ticket without them. Done when
   `greenlift programme check docs/programmes/<slug>` exits 0 and
   `greenlift programme frontier docs/programmes/<slug>` lists at least one
   ticket.
4. **Fan out research.** Start one run per research ticket, as inspect runs
   with no claim. Wait for every
   run, then write each Resolution, `status = "closed"`, and the
   `gist:` line yourself; the runs write nothing in the programme
   directory. Done when `check` exits 0.
5. **Approve.** Print the overview, wrapped to 80 columns with no colour or
   emoji: the Destination; the tickets in run order with their blockers; the
   person's own hitl tickets; Not yet specified; Out of scope; and what the
   research changed. Then ask with AskUserQuestion, options `Approve`,
   `Request changes` and `Discard`:
   - `Approve`: set `status = "approved"`, `approved = "<today>"` and
     `charter_tickets = <the number of ticket files>`.
   - `Request changes`: edit the map, then ask again.
   - `Discard`: ask whether to keep the map as `abandoned` (findings on
     record, why in `## Handoff`) or delete it.
   - No answer leaves `status = "proposed"`.

   A session with no person to ask prints the overview and stops with
   `awaiting approval: set status = "approved" and approved = "YYYY-MM-DD" in <path>`.
   Done when the map's status is approved, abandoned or deleted, or the
   awaiting line is printed.
6. **Commit** through the `worktree-task` skill. Before it, run
   `greenlift install --git --write` in the map's repository: it sets the
   clone's `programme-map` merge driver and adds the line
   `docs/programmes/*/map.md merge=programme-map` to `.gitattributes`
   (an existing `merge=text` line is an opt-out and is left as it is).
   Include any `.gitattributes` change in the same commit; run it again
   and it changes nothing. Charting resolves nothing
   but research. The drive starts only once that commit is on origin/main.

## Resume a programme

A programme is run only by the tick's drive. A request to work a ticket,
to say what is next or to resume a programme drives that programme: there is
no session that works one ticket on its own, and no `next:` prompt names one
ticket. A ticket the person names starts first among the ready ones.

0. **Find the map.** Run `greenlift programme list` (from `~/Developer/...`
   or any repository beside the one that holds it) and match on the
   destination or the programme's name. If nothing matches, ask the
   person; never chart a second map for the same work. The path may be in
   a linked worktree (a programme with unpushed work there), or absent on
   disk when the last column is a ref (origin alone holds it); `frontier`
   on that path reads the same source. Done when one map path is chosen.
1. **Read** `map.md`: when `list`'s last column is a ref, with
   `git show <ref>:docs/programmes/<slug>/map.md` in the repository, since
   the file may be absent on disk. Done when the Destination, Notes and
   Handoff are read.
2. **Drive it.** Run `greenlift programme drive <slug> --dir <dir>`, as the
   tick does. Every line that resumes work names the programme to drive, as
   `resume <repo> <slug> drive: <ticket ids>`.

## Drive a programme

Once the person approves a programme, that approval covers its tickets: no
ticket plan is approved again, and no `next:` prompt waits for the person.
Greenlift drives it. The tick, a launchd job that runs `greenlift programme tick`
every minute, runs `greenlift programme drive` over every approved or standing,
unpaused map, so no driver session exists: no lease, no capacity wait and no
200k clear. A person who drives by hand runs the same command, the same code
and the same lock:

```bash
greenlift programme drive <slug> --dir <dir>      # one pass; --all for every map
greenlift programme drive <slug> --dry-run        # what a pass would do
```

While a real relais state directory stands beside the default greenlift one (no
`GREENLIFT_STATE_DIR`), `tick` and `drive`, `--dry-run` included, refuse the
whole pass with exit 3 and start nothing: run `greenlift migrate --dry-run`.

One pass, under the programme's drive lock (a busy lock skips the pass):

- it starts nothing while `greenlift orchestrator stop` is in force, when the
  map is not approved or standing (a map with no front matter stays a hand
  drive), when its `pause` holds, or when the map's `source` is the working
  tree instead of a ref;
- it reads the launches, releases the claim of each ended one, and turns a
  `DONE <PR>`, a `HELD <reason>` or a session that ended with no report into
  one event;
- it pushes the branch of one ended ticket session a pass (`greengate land
  --detach`, no pull request, 5 minute wall) when the worktree holds commits
  that are on neither the base nor origin: a session that ended with no report
  cannot push for itself. A refused gate holds the ticket (`push_failed`, the
  gate's reason; the same head is retried after an hour) and the worktree stays;
- at most every 10 minutes it starts `greenlift programme stranded` detached,
  which finishes what gone sessions left in every driven repository (push,
  open the PR, rerun cancelled checks, rebase, merge a reviewed green PR; one
  green PR of a repository at a time, in its turn of the merge line) and
  holds with one page what it must not touch (ADR-0023); red, conflicting or
  unreviewed work becomes an `ended` or `finish` event, taken before a new
  ticket starts;
- it reads the frontier and `greenlift programme capacity`, and `--all` puts
  every map's ready tickets in one order: resumed from a branch
  (a ticket the network cut off first among them), bumped,
  factory lane, approved map, standing map. It claims the first ones the host
  has places for (slot cap + 2, counted over every map; none while the load
  is over its limit) and starts each with `greenlift programme launch --detach`. A pass
  that finds no free slot does nothing but say why; the next tick tries again.
  A bumped ticket that is ready and does not start says why: `bump waits <id>:
  <reason>` in `pass.log`, `ticket_bump_waiting` in `events.jsonl` once per bump
  and reason, and a `waits:` line under its row in `greenlift programme bumps`
  (scripts read `--json`, field `waits`). Six hours refused by the worktree
  budget writes `ticket_bump_stuck` and pages once; `greenlift programme reap --all`
  is the remedy. The order does not change: the freed place goes to the next
  ticket whose repository can use it.
  A bump is spent only once a launch made after it has worked (a report, 5
  minutes alive with an exit status, or a cluster actor started). One that did
  no work keeps the bump and is started again at most twice before it is
  judged as any ended launch.
  A ticket session is never a subagent: it outlives the pass and has
  its own working directory. The panel and the implementation review still
  run on every ticket; their recorded verdicts are the audit record;
- while the API cannot be reached it starts no Mac ticket session and no event
  run. A ticket session or event run that ends on a connection error
  (`ENOTFOUND`, `ECONNREFUSED` and their kin) trips a host-wide gate in
  `<state>/orchestrator/outage.json`; only a probe (a DNS lookup and a TCP
  connect, 10 s) clears it, so a pass with no such error makes no network call.
  The probe waits 60 s, doubling to 600 s, jittered. The pass says `api
  unreachable since <t>: <host:port> <cause> (<n> failed probes)`, the notifier
  pages `NETWORK DOWN` once a day, and the pass that clears it says `api
  reachable again`. A cut-off ticket makes no `ended` event: it starts first,
  on its branch, once the probe answers; the 25th such session in a row makes
  the event. Event runs that died of the network wait for the gate and spend no
  attempt. The probe target is `GREENLIFT_API_PROBE` (`host:port`), else the
  proxy of `HTTPS_PROXY`, else `ANTHROPIC_BASE_URL` (both as Claude Code's
  `settings.json` and then the environment give them), else
  `api.anthropic.com:443`. `GREENLIFT_API_PROBE=off` disables the gate. A
  launchd tick reads the variable only after `greenlift install --watcher
  --write`. Cluster starts and hand `launch` and `relaunch` are not gated;
- every start on the Mac asks the host cap (ADR-0024): this walk, `greenlift programme
  relaunch` and a hand `greenlift programme launch` count the same places and
  read the same load gate. With no place the two commands start nothing, exit 3
  and say `host_full`, `load_high` or `starts_busy`. An event run refused this
  way ends with `HELD wait: no host place`; the next pass releases its ticket,
  and the walk starts it when a place is free, with no further model run and no
  page. `greenlift slots` shows the count (`ticket sessions: 4 of 5 running`).
  A launched session takes a place while its process lives, claim or not
  (ADR-0027): `greenlift programme watch --all` lists one with no claim,
  marked `ticket closed` or `no claim`, and only a person ends it;
- a ready ticket takes a cluster seat before a Mac place (ADR-0025) when the
  machine settings hold a `[drive.cluster.<repo>]` launcher for the map's
  repository and `[resources] cluster_seats`, the ticket names no other
  repository and has no `place = "mac"`, and a seat is free. The pass says
  `launched <id> … in the cluster`. A full or loaded Mac does not stop it. An
  actor that never started (`cluster start failed <id>: …`) sends its ticket to
  the Mac until the next UTC day. An actor cannot merge: on its
  `HELD fork-pr …: <PR>` the pass runs `greengate ship` itself, when the pull
  request is the actor's own fork's `prog/<slug>/<id>` branch, says
  `shipped <id> <PR>` and folds it as `DONE <PR>`; one still pending is asked
  again for 2 hours, then held. When a session held for a tool the actor lacks,
  the event run writes `place = "mac"` in the ticket and relaunches it.
  The person writes the settings, in machine.toml:
  `[resources]` `cluster_seats = <n>`, and `[drive.cluster.<repo>]` with
  `launcher = "/abs/path"`, `fork = "<owner>/<repo>"` (the fork the actor pushes
  to) and, optional, `resume = "<command with {session}>"`.
  `relaunch` always starts on the Mac;
- a model runs only for an event, as one fresh `claude -p` with the ticket
  file and the event as its whole context: a `DONE` goes to the small model
  (fold the closure, sort every leftover: file, decide or hold), a `HELD` or a session that ended with
  no report, unless it is salvaged (below), and a drained map go to the larger one (read the branch and the PR,
  then relaunch, close or hold with a reason; write the closing `## Handoff`
  PR and, when every ticket is closed, `status = "done"`). Both are named by
  `GREENLIFT_DRIVE_SMALL_MODEL` and `GREENLIFT_DRIVE_LARGE_MODEL`. Every
  `done` run of a ticket works on the branch `prog/<slug>/<id>-<session8>-fold` and takes
  up its pull request and worktree when an earlier run left them; a run that
  follows another also gets the newest earlier clean answer, so one fold opens
  no second pull request. At most 3 judgement
  runs a pass and 60 a day per programme (`done` runs have their own 6 a pass
  and 200 a day), and the host runs at most as many at once as ticket sessions
  (slot cap + 2, a count of its own), none started while the load is over its
  limit: one held back spends no attempt and the next pass tries it again.
  Their cost counts toward the spend ceiling. A run that fails is retried up to 3 times, then reported;
  each run works in its own worktree. After a long stop the queued events are
  released a few at a time, not as one run per map: a pass starts runs only for
  the free places, and the rest stay pending for the next passes. `ended` and
  `held` events reserve their places first, map by map in the order the drive
  visits them; `greenlift slots` shows the runs alive (`event runs: 4 of 5 running`);
- a ticket whose newest Mac launch ended held (or with no report) and left an
  unmerged `prog/` branch starts again by itself, once, first in the order and
  with no model run (`salvage <id>: …`, ADR-0026): the brief carries the end of
  the earlier session's answer, made safe to read, and tells the session to
  resume from the branch. A session stopped by a signal restarts too: a `held:` line
  on the ticket keeps it stopped. A `HELD` that names the person, sudo, a secret, a physical
  step, a wait, a rework or a preview, a bare `HELD`, a size handoff, a second
  counted hold and a ticket the map keeps back are judged by an event run
  instead, and stay out of the frontier until released. On a map the tick drives, release it
  with `greenlift programme rearm <slug> --held --ticket <id>`: the launches
  that ended before the release stop pinning it, and the next pass starts it
  (on its `prog/` branch when one exists) once it is due and no judgement run
  of it is at work; that launch clears the release. To have the hold judged again
  instead, `greenlift programme rearm <slug> --rerun --ticket <id>`: the next
  pass runs one more model run for the held event, which relaunches, closes
  or holds the ticket. Each held or report-less launch is recorded with its
  reason, and a ticket's third such hold bounces it: the person is paged once
  (`BOUNCED <slug>/<id>`, one line per hold), and the walk, `relaunch`, and a
  `launch` by a pass or an event run refuse it (exit 8, `"stopped":"bounced"`)
  until `rearm --held` or `--rerun` forgives the holds and the count restarts.
  An event run that meets the refusal ends `HELD person: bounced` and never
  rearms. A `HELD wait:` report, a ticket held on an open `held_on` cause, a
  size handoff, a stranded branch and a dirty worktree do not count. A hand
  `claim`, `launch` or
  `relaunch` there exits 8 and names this command. On a hand-driven map (no
  front matter), `greenlift programme relaunch <slug> <id>` claims it and
  launches it detached; it never steals, and prints JSON facts when a live
  session holds the ticket or it is not open. A ticket still held after its
  run is appended as `ticket_held`, with a `reason` (scrubbed of known secret
  shapes) and a `class` the digest counts, to
  `<state>/orchestrator/events.jsonl`, the file the notifier reads to page
  the person;
- on a map with a `## Goal anchor`, the fold judges the closed ticket against
  it and ends its answer with `drift: serves|widens|contradicts — <line>`.
  `widens` files a `grilling` ticket the widening follow-ups wait on;
  `contradicts` files a `mode = "hitl"` decision ticket and sets the map's
  `pause` until it closes, in the fold's PR. The next pass appends
  `drift_contradicts` to `events.jsonl` and the notifier pages `PAUSED`, or
  `HELD` when no pause is seen; a fold with no drift line is recorded as
  `drift_missing`. Every fold ends with a `left:` line (`left: none` or
  `left: filed <ids|-> ; hitl <ids|->`); a `Done` fold run with no readable one,
  or that ends `left: unread`, is recorded as `left_missing`, which the digest
  lists and never pages. When no pause
  landed, the drive starts nothing: any `pause` on the map releases that
  hold, so a person who judges the verdict wrong adds a pause, then removes
  it;
- a pass removes the worktree of a closed ticket with no session at work
  (`prog/<slug>/<id>`) once its work is on `origin/<base>`: a clean tree, no
  process inside, never `--force`; a probe that cannot answer keeps it
  (`greenlift programme reap` runs this step alone). Under a free-space floor
  (`GREENLIFT_DISK_FLOOR_GIB`, default 15) a pass starts nothing and the tick
  pages `disk_low` once; about hourly the tick starts the worktree sweep;
- the git reads a map's pass makes itself share 300 s of the time at least
  one of them runs (`GREENLIFT_DRIVE_READS_WALL_SECS`, 1 to 86400). Past it the
  pass fails, naming the read that was cut and the command that times it by
  hand, and the next map runs; raise the wall with the variable when a map
  needs more. A read cut in a later step takes that step's
  fallback, and the pass fails once it has settled;
- with `--all`, the git reads that order the maps have the same 300 s and the
  same variable, and each repository's reads at most a third of it. What is cut
  is one `timed out after` line per repository (and one that counts those never
  started), the maps read before it run, and the drive exits 1;
- a repository's ticket worktrees share one disk budget (f200). A worktree
  is measured when its session ends, and again at its reap. The footprint
  is the largest of the last 5 sizes. A pass then starts at most
  `(free - floor) / footprint - in flight` of that repository's tickets,
  counted over every map of the repository. A ticket is charged to the
  repositories it builds in: one whose `repos` leave out the map's own
  repository is gated by the budgets of those it names, not the map's, and
  its launch record keeps their keys (`charged`) so their in-flight counts
  it. A full one holds that ticket alone and says `skipped <id>: worktree
  budget (<repo> allows 0)`; a named repository with no footprint leaves the
  ticket charged to the map. A capped pass prints
  `worktree budget: …` and appends one `worktree_budget` event per
  episode. A held ticket keeps its worktree. A day after its session ended,
  if its branch is on origin and its tree is clean, the pass gives back its
  ignored `node_modules`, `target` and `.venv`. A relaunch reinstalls them;
- **main is red**: before it starts a ticket, the pass reads the last
  completed CI runs on the default branch of each repository the ticket
  touches (GitHub, through `gh`, cached 5 min). It judges per job, never
  from the run's conclusion: a job is red when it failed (with a step run)
  on two consecutive runs of its workflow, or on a re-run attempt; a
  `cancelled`, `skipped` or never-started job is not. One failure is
  `suspect` and blocks nothing. While a repository is red, the pass starts
  no ticket on it except a `repairs_main = true` ticket, which goes first,
  and says once per change `main red since <sha9>: <jobs>` (`main_red` in
  `events.jsonl`; `main_green` when it lifts; `main_red_stuck` past 6 h).
  It files one repair ticket per red through a `main_red` event run, which
  reuses an open ticket or PR that names the job and sha, and files a new
  one with `greenlift programme new-ticket follow-ups --name "<name>"`. When git
  does not say whether one exists, the pass files none and looks again. A `HELD wait: main red` event runs again on the first
  green pass. CI that cannot be read (no `gh`, no auth, not GitHub) fails
  open with one warning. `GREENLIFT_MAIN_RED_GUARD=off`, or `[drive]
  main_red_guard = false` in `machine.toml`, turns the guard off. `greenlift
  programme list` shows `main red since …` from the cache.

The person's controls are `greenlift orchestrator stop` and `start`, the spend
ceiling, and a map's `pause` key. A session with a terminal attached is the
person's: the tick never touches it. Never enter plan mode while a drive
runs.

### The ticket protocol

What each ticket session does, by the ticket's type. `greenlift programme
launch` builds its brief from this section:

- **research**: the session runs the inspect run and lands its Resolution
  with `status = "closed"` and a `gist:` line in its Resolution, in its own
  PR, by the code protocol below with no plan: the launcher prints only the
  session's last line, so the Resolution text cannot travel back. The next
  pass then reads the closure, so the dependents start in this drive.
- **a code or config change**: the session runs the whole `worktree-task`
  loop itself, in its own transcript, and reports only at the end. The claim
  was handed to it: it runs `greenlift programme claim <slug> <id> --dir <map
  dir>` again at each commit on the ticket, which refreshes it:
  1. starts `worktree-task` on `prog/<slug>/<id>` and writes the plan as
     `docs/plans/<date>-<slug>.md`, without plan mode, with
     `ticket: <map-repo>:<slug>/<id>` in its front matter. When that
     branch already exists (a relaunch after a dead session), it first runs
     `git fetch origin` and, where origin has the branch and the local one is
     only behind it, fast-forwards; then it continues in the branch's worktree
     (`git worktree list`) instead of a new one. It never continues in a
     detached worktree (the launch detaches one whose branch it set aside,
     keeping the old tip in `refs/set-aside/<slug>/<id>/`): for a local branch
     that has no worktree it adds one, on a new path if the old directory
     stands. With no local branch, it makes the worktree from
     `origin/prog/<slug>/<id>`, tracking it. When the map has a
     `## Goal anchor`, the plan copies the text of each goal the ticket
     `serves` and its `invariant`, if any, into its Goal;
  2. runs the `plan-review` skill on that file. A `rework` that survives
     round 2 holds the ticket. The panel, and the implementation review at
     step 4, judge each step against those goals and that invariant: a step
     that serves no copied goal, or breaks the invariant, is a finding;
  3. lands the plan commit, implements, verifies, and writes the ticket's
     Resolution with `status = "closed"` and a `gist: <one line>` line, and
     edits no map file (on greenlift newer than v0.99.0, see Who writes the map),
     so two sibling closures never conflict there, so the reviewed tree is
     the pushed tree;
  4. runs F4b itself: `greenbelay tree-sha --block`, then
     `implementation-review` and the declared profiles. The push check reads
     them from the session's side transcripts. A rework that survives its
     delta holds the ticket;
  5. pushes with `amont land` and runs `merge-when-green`. When a sibling
     merged first and the rebase changes the tree, it runs step 4 again on
     the new tree before the push;
  6. reports once: `DONE <PR>` or `HELD <reason>`, the fog its answer made
     precise and anything now outside the Destination. It does each step its
     plan names that a tool on the host can do, and lists what is left under a
     plain `leftovers:` heading (to file, or only the person can run), never as
     a list addressed to the person; the fold files it.

  A **size handoff** (worktree-task's size boundary, a ticket's own
  `## Handoff`) is always pushed: after committing it, the session runs
  `git push origin prog/<slug>/<id>` (through `amont land` when the push
  gate asks for it), no PR. A session cannot tell which node relaunches the
  ticket, and an unpushed branch is invisible to any node but its own; the
  push costs one commit. `greenlift programme frontier` and `launch` already
  see an `origin/prog/...` branch, so they read a pushed handoff like a
  local one.

- **grilling**: the session takes its recommended option and lands the
  decision and why as research does.
- **prototype**: the session picks its recommended approach, then builds the
  artifact or runs the experiment the ticket asks for: a recommendation does
  not answer an empirical question. A code change goes through the code
  protocol, an evidence-only result through research's. A prerequisite only
  the person can give holds it.
- A grilling or prototype Resolution reads
  `decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/<slug>/<id>.md`.
- **Held, not failed**: a ticket is held when it needs a secret, `sudo` or
  a physical step, or when a rework survives its delta. A decision is never
  a hold reason: the drive takes the recommended option, or files a `grilling`
  ticket. Its dependents wait;
  the rest of the map runs. A `greenlift run` that prints `held: budget cap`
  (its capped attempt and its one escalation failed under a budget
  downshift) holds the ticket too: report `HELD budget: <what failed>`, and
  the tick starts it again on a later UTC day. A UI ticket is not held for a preview: the
  person's approval of the programme covers it, and it ships with the guide
  and screenshots in its pull request (ADR-0098).
  A `HELD` for a push-preview refusal on a branch with no plan naming the ticket is
  relaunched, not held: the launch brief tells the new session to add the plan and land.
  Before it reports `HELD`, the session commits what the ticket holds and
  pushes its branch (`git push origin prog/<slug>/<id>`, through `amont land`
  when the push gate asks), as a size handoff does: a worktree is never the
  only copy of the work. `ticket_held` records whether the branch was on
  origin (`pushed`: true, false, or null when git could not answer), and an
  unpushed hold prints the push to run.

### Who writes the map

A ticket agent writes only its ticket file: the Decisions list is built by
`greenlift programme show` from the closed tickets' Resolutions (their
`gist:` line, else the first line after `decided-by:`), so sibling closures
do not conflict in the map. This needs a greenlift newer than v0.99.0: an
older `check` still asks for a `(<id>.md)` line under Decisions so far, and
the agent adds it. A map's hand-written lines stay valid and are listed
under Map notes. The event's model run writes
every other section. It **reconciles** each report in its own worktree:
every leftover sorted by the leftovers rule (file it with `greenlift programme new-ticket <slug> --name "<name>"`
as an `afk` ticket, exit 23 sending the line back to the inbox;
decide it with `decided-by: agent (ADR-0080)`, or hold it as a `hitl` ticket
only for a secret, sudo or a physical step), clarified fog removed from Not yet
specified, tickets past the Destination ruled out with their dependents
updated. A new ticket within the Destination runs in this drive, at most 5
per drive; the rest are filed and listed in the summary. Then
`greenlift programme check <dir>` exits 0. An empty
frontier does not end the drive while fog or follow-ups are unfiled:
fog that stays unresolved is held or ruled out of scope, with its reason.

## Abandon a programme

Refuse while a claim on its tickets is live: release it first. Then set
`status = "abandoned"` in the map's front matter, write why in `## Handoff`,
and delete its `prog/` branches only once their merged or pushed work is
confirmed.
