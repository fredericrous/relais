---
name: programme
description: Chart or resume a programme, which is work too big for one session, as a map of decision tickets in the repository. Use whenever a new project or initiative starts; when the person says it is big, too big for one session, or to plan it as a programme; and when they ask what is next on a programme, or to resume one.
---

# programme

A programme is work that needs more than one session, or that holds
decisions nobody can state as a question yet. It is charted as a **map**,
`docs/programmes/<slug>/map.md`, in the repository that owns the outcome.
Beside the map is one **ticket** file per decision. Any session resumes the
programme from the map and `relais programme frontier`, not from pasted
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
## Notes
<domain, skills every session reads, standing preferences>
## Decisions so far
<optional, hand-written: decisions no ticket carries. `relais programme show` lists the closed tickets from their Resolutions>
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
tool lists the programme as ready, `claim` exits 8, and `next --from` parks.

A ticket, `<id>.md` (the id is the file stem, for example `t03-storage`):

```markdown
+++
type = "research"        # research | prototype | grilling | task
mode = "afk"             # afk (agent alone) | hitl (needs the person outside a drive)
status = "open"          # open | closed | out-of-scope
blocked_by = ["t01-auth-model"]
repos = ["relais", "amont"]   # the repositories it touches; default: the map's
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

A `task` ticket may also hold a follow-up measure that a plan schedules for
later: it carries a due date, and `relais programme frontier` lists dated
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
| research | afk | a relais `inspect` run or an Explore agent; several may run at once |
| prototype | hitl | a cheap artifact to react to: a mockup, a stub, a rough take. Outside a drive, the person reacts to it. In a drive, the agent runs the experiment and takes its recommendation, `decided-by: agent` (ADR-0080) |
| grilling | hitl | Outside a drive, the person answers: AskUserQuestion, two to four options, recommendation first, in rounds (below). In a drive, the agent takes the recommendation and records `decided-by: agent` (ADR-0080) |
| task | afk or hitl | a relais run, or an exact checklist for the person; it only unblocks a decision |

**Grilling rounds.** A grilling ticket is a design tree, not one question.
Its frontier is every open question whose prerequisites are settled: the
questions that can be asked now without guessing at answers not yet heard.
Outside a drive, ask the whole frontier in one round, numbered, each with its
recommended option first and worded so that "yes" accepts it (AskUserQuestion
takes four per call; a larger round takes several calls, sent together). Then
recompute the frontier from the answers and ask the next round. In a drive no
question is asked: the agent walks the same frontier and takes each
recommendation. A question that depends
on one still open in this round waits for a later round. Facts come from an
agent, never from the person: a question a filesystem or tool check settles
is sent to an Explore agent, and the rest of the frontier is asked while it
runs. The grilling is done when the frontier is empty; its Resolution names
each branch and its answer. Outside a drive, do not act on the decisions
until the person has confirmed the shared understanding. In a drive, the
agent takes each recommendation and records it, as the per-type list under
"The ticket protocol" says.

A ticket resolves a decision, not a deliverable. The build happens
afterwards, as ordinary plans. When the answer is a lasting decision for
every repository, record it as an ADR, and link the ADR from the
Resolution.

## Chart a new programme

1. **Name the destination.** Grill the person until the Destination is one
   or two lines they agree with: it is agreed with the person, never written
   for them. Charting writes `status = "proposed"` in the map's front
   matter. Done when it is written in `map.md`.
2. **Map the frontier, breadth first.** List the open decisions across the
   whole space before going deep on any one. If no fog shows up AND the
   work fits one session, stop and say "medium tier: use plan mode".
   Multi-session work with every decision clear still gets a map. Done when
   each decision is a ticket or a line under Not yet specified.
3. **Write the files.** Make a question a ticket when you can state it
   precisely now, even if it is blocked; otherwise it is fog. An afk
   ticket requires `## Look at` and `## Answer looks like`; `check` warns
   on an open afk ticket without them. Done when
   `relais programme check docs/programmes/<slug>` exits 0 and
   `relais programme frontier docs/programmes/<slug>` lists at least one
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
   - `Approve`: set `status = "approved"` and `approved = "<today>"`.
   - `Request changes`: edit the map, then ask again.
   - `Discard`: ask whether to keep the map as `abandoned` (findings on
     record, why in `## Handoff`) or delete it.
   - No answer leaves `status = "proposed"`.

   A session with no person to ask prints the overview and stops with
   `awaiting approval: set status = "approved" and approved = "YYYY-MM-DD" in <path>`.
   Done when the map's status is approved, abandoned or deleted, or the
   awaiting line is printed.
6. **Commit** through the `worktree-task` skill. Charting resolves nothing
   but research. The drive starts only once that commit is on origin/main.

## Resume a programme

A programme is run only by a driver. A request to work a ticket,
to say what is next or to resume a programme drives that programme: there is
no session that works one ticket on its own, and no `next:` prompt names one
ticket. A ticket the person names starts first among the ready ones.

0. **Find the map.** Run `relais programme list` (from `~/Developer/...`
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
2. **Drive it.** Run the loop below from its step 0. Every line that
   resumes work names the programme to drive, as `resume <repo> <slug>
   drive: <ticket ids>`.

## Drive a programme

Once the person approves a programme, that approval covers its tickets: no
ticket plan is approved again, and no `next:` prompt waits for the person.
One **driver** session runs the map: it claims, starts each
ready ticket as its own independent session with `relais programme launch`,
folds what the sessions report into the map, and clears itself whenever its
context passes a bound, with sessions still running. A ticket session is
never the driver's subagent: it outlives the driver and has its own working
directory. The panel and the implementation review still run on every
ticket; their recorded verdicts are the audit record.

### The loop

0. **Check the source.** Run `relais programme list --json`. The map's
   `source` must be a ref, not `working-tree`: a checkout with local
   programme work ignores the closures on origin. Otherwise stop with one
   line, `cannot drive <map dir>: local programme work in <checkout>; land
   or push it, then drive again`.

   Also refuse, before any claim, a map whose `relais programme list --json`
   `status` is not approved, standing or legacy: stop with one line naming
   the status, `cannot drive <map dir>: map is <status>` (proposed and
   abandoned are the usual ones). A paused map is the same refusal:
   `relais programme next --from <repo>:<slug>` prints `parked: paused`
   (it wins over `parked: next due <date>`) and the driver stops with
   `safe to /clear; parked: paused`; the watcher resumes nothing of it.

   Then adopt what runs: `relais programme launches <slug> --dir <dir>
   --json --prune` lists the sessions `relais programme launch` started for
   this programme, whichever driver started them, newest per ticket (the
   driver's own claims are left out), and afterwards deletes the files of
   closed tickets and of launches that ended with no report over 7 days ago.
   Read each row's `state`:
   - `running`: this driver's session from now on. It counts against
     capacity (step 2) and gets one background `relais programme wait
     <slug> <id> --dir <dir>` call, read like a launch's end (step 3);
   - `done` or `held`: fold the report as a launch's (step 4);
   - `ended`: list the ticket as held, with the row's `reason` and
     `claude --resume <session>`;
   - `unrecorded`: a live claim no launch record explains. Count it against
     capacity and list it as held, `unrecorded, claim held`; step 1's
     `relais programme watch` frees it once its session is dead.
1. **Watch, then read the frontier.** A claim holds 8 hours after its last
   refresh; `watch` spares the driver that wait for a session that is gone.
   At every refill, first run, in a fresh `tmp=$(mktemp -d)` removed at the
   end of the refill:

   ```bash
   relais programme watch <slug> --dir <dir> --json --end-dead >"$tmp/watch.json" 2>"$tmp/watch.err"; rc=$?
   ```

   Parse the rows from `watch.json` only, and read the `freed` and
   `skipped` lines from `watch.err` only. Read each `ticket` row (skip a
   `driver` row) and print one status line per ticket, the session id in
   full and the resume command last:
   - `dead`: relaunch only on a `freed <session>` stderr line with no
     `failed <session>` line beside it, never on the row's `state` alone.
     Its tickets then have no claim: each one with no merged PR is claimed
     and launched again (steps 2 and 3), even with a `prog/` branch, and its
     new session continues on that branch. Under the kill switch (t23)
     `skipped N dead driver(s): orchestrator stopped (<source>)` replaces
     every resume, once per change, and the dead drivers are freed as usual.
     `skipped <session>: now <state>`
     reads as that state; `skipped <session>: now holds no claim` relaunches
     nothing this refill (its claim went elsewhere). Any other line for it
     (`failed`, `lock busy`), or none, prints `<ticket name>: held: watch
     unknown (claude --resume <session>)`;
   - `silent`: print `<ticket name>: held: silent <silent_min> min (claude
     --resume <session>)`. Its claim stays and still counts against
     capacity; kill nothing;
   - `alive`: its claim stands. This is the only session whose claim the
     driver waits out, up to its 8 hours;
   - `unknown`: print `<ticket name>: held: watch unknown (claude --resume
     <session>)`, for the person; never relaunch it. A row with `actor:
     true` runs in a cluster actor (no process on this host is not its
     death): print its `resume` field instead of `claude --resume`, or
     `no resume command recorded`;
   - `ended`: no line here; step 0's `launches` row reports it.

   `rc` 1: report the stderr lines. When `watch.json` parses, read its rows
   as above, so only a `freed` session is relaunched; otherwise print
   `<ticket name>: held: watch failed, <stderr line>` for each ticket a
   claim holds and relaunch nothing. `rc` 2: a usage error in this command;
   report it and relaunch nothing. Either way go on to the frontier: a
   wrong `dead` would start a second session on a live ticket, a missed one
   costs only the wait.

   Then run `relais programme frontier <dir> --json`,
   without `--no-fetch`, and parse stdout only (`[]` is nothing ready).
   Keep the open tickets with every `blocked_by` closed, no `prog/` branch
   (or one `watch` freed this refill) and no live claim. Skip a ticket
   whose `due` is after today (compare the
   date; `overdue: false` does not tell today from later), and one the
   map's `## Handoff` or step 0 lists as held.
2. **Claim what can start now.** Run `relais programme capacity --dir
   <dir> --ready <n> --json` (on a standing map, without `--ready`),
   where `<n>` counts the step 1 tickets this driver could start now and
   has not claimed, and read `free`: the host's slot cap less the programme's
   tickets in flight (its live claims) and the slots other sessions hold;
   with no host slots it is 1 less the tickets in flight. A session waiting
   on a review still holds its claim, so it still counts. `free` already
   counts every running ticket session, launched or adopted, since each
   holds its ticket's claim: subtract nothing more. Any other exit than 0:
   report its stderr line and stop. Start every ready ticket the capacity
   allows, now: never hold one back for a later clear, to avoid a
   release-note conflict, or because a
   Handoff names a lower cap than this rule gives. Claim only that many,
   each with
   `relais programme claim <slug> <id> --dir <dir>`. One session may hold
   several claims. Read each exit status, and its stderr, since exits 1 and
   3 each carry more than one cause:
   - 0: launch its session (step 3).
   - 3 with `is held by` on stderr: another live session holds it; skip it.
   - 1 with `stayed held for` on stderr: the lock timed out; retry once,
     then skip it this round.
   - 2: no session id, or the ticket is not open; stop the loop and report
     it.
   - 8: the map is not approved (proposed, abandoned or invalid status) or
     is paused (its `pause` key has not lifted);
     skip the ticket, never retry.
   - any other exit, or a 1 or 3 without those words: report the stderr
     line and stop.

   Never start a ticket whose claim did not exit 0.

   **Ticket demand.** `--ready <n>` records this map's unclaimed ready
   count as a want record, which a standing map (the follow-ups) reads: it
   leaves that many slots free, and keeps 1 slot free while any ticket
   driver is live with ready work (at a cap of 2 or more). A record not
   refreshed for 5 minutes stops counting.
   - After this round's claims, run capacity again with `--ready` set to
     what is still unclaimed, so a launched ticket stops counting as
     demand.
   - While unclaimed ready work remains, rerun it every 2 minutes, also
     while launched sessions run and past the 30-minute wait below: a
     record left unrefreshed ages out.
   - When the drive stops (step 7), run `relais programme capacity --dir
     <dir> --ready 0` so its demand clears at once. A clear (step 6) keeps
     the record: the next driver refreshes it.
   - An exit 2 with `unexpected argument` on stderr means an older relais:
     rerun without `--ready`, and print `ticket demand not recorded (upgrade
     relais)` once per drive.
   - A `relais: warning: --ready` line means the demand was not recorded
     (the answer still holds): report it once and go on.
   - On a standing map, `--ready` is ignored with a warning: pass none. Its
     `--json` names the maps it leaves slots to in `yielded_to`.

   With capacity 0 and ready tickets left, wait (recheck every 2 minutes,
   at most 30 minutes, printing `waiting: <n> ready, 0 slots free`, and on
   a standing map whose `yielded_to` is not empty, `waiting: <n> ready, 0
   slots free (leaving slots to <slugs>)`), then report: no capacity is
   not the end of the programme.
3. **Launch the sessions**, one `relais programme launch <slug> <id>
   --dir <dir>` per claimed ticket, each as its own background Bash call in
   one message, so they run together. The command hands the driver's claim
   to a fresh session id, starts `claude -p` on the ticket with the ticket
   protocol below as its brief, waits, and prints the session's last
   `DONE <PR>` or `HELD <reason>` line: its exit is the end signal. A launch
   whose session runs in a cluster actor (a `RELAIS_LAUNCHER` program, or
   `--actor`) is recorded as one: `watch` never judges it `dead`.
   Read it:
   - 0: the report is the line it printed;
   - 1: when stderr has a `next: relais programme claim` line, nothing ran and the claim is
     released: claim again and launch once more, then list the ticket as
     held. When it says `lost sight of session`, the session may still run:
     do not retry, list it as held with its `claude --resume <id>` line.
     Any other 1: report the stderr line and list the ticket as held;
   - 2: usage; fix the command, never retry unchanged;
   - 3: the claim is not the driver's; nothing started, do not retry.
     Also 3 with `orchestrator stopped (<source>)` on stderr (the kill
     switch, t23): nothing started and the claim stays with this driver.
     Report the stderr lines and stop the drive; `relais orchestrator
     start` lifts the switch, and a later drive launches the ticket;
   - 4: the session ended without a report; read the lines it printed,
     check the branch and PR they name before the ticket is claimed or
     launched again, and decide; `claude --resume <id>` continues it.

   `relais programme wait` exits as `launch` does (0, 1, 2, 4) for a session
   this driver did not launch, and 10 when the ticket has no launch record:
   run `launches` again.

   Print `<ticket name>: started` as each launch goes out, and one status
   line when it ends (`closed <PR>`, or `held: <reason>` carrying the
   `claude --resume <id>` command for exit 4). Never kill a launch's Bash
   call, except at a clear (step 6): the session goes on and keeps the
   claim, and the launcher's death only loses the wait.

   A killed launcher leaves its session running with its result in
   `launches/<id>.json`. Never enter plan mode while a drive runs: the
   driver would stop.
4. **Report and refill.** Print one status line, never a question, at each
   change: `<ticket name>: started | closed <PR> | held: <reason>`. When an
   session reports, fold its closure into the map (below), run step 1
   again and start what became ready. A ticket never waits for a slower sibling: each
   closure frees its own dependents.
5. **Resume.** A driver after a clear adopts and never relaunches: the
   sessions step 0 lists as `running` are waited on, never claimed or
   launched again, and a claim on them exits 3. A ticket held by another
   session's claim is waited on only while step 1's `watch` reports that
   session `alive`: a `dead` one is freed and launched again, a `silent` or
   `unknown` one is listed as held. An open ticket with a
   `prog/` branch, no live claim, no running launch and no merged PR is
   listed as held, with its branch, never restarted unseen. One whose
   ticket file on that branch has a `## Handoff` (a size handoff) is claimed
   and launched again: the new session continues from that handoff.
6. **Clear at the bound.** When this driver's context passes 200k tokens,
   clear at the next status line, whatever is running. There are no waves:
   never wait for every session to report, and never hold a ready ticket
   back for a clear.
   - Fold what has reported, then stop each of this driver's own `relais
     programme launch` and `relais programme wait` background calls with
     `TaskStop`. The sessions run on and keep their claims. A call left
     running ends during the clear-relay's countdown, starts a turn, and the
     relay disarms;
   - write no Handoff and open no pull request for the clear: the launch
     records, the claims and the `prog/` branches carry the state, and the
     next driver reads them at step 0;
   - when the session started less than 2 minutes ago, wait until it is
     2 minutes old: the clear-relay does not fire twice within 120 s;
   - end the answer with the line, last:

     ```
     safe to /clear; next: `resume <repo> <slug> drive: <running and ready ticket ids>`
     ```

   The clear-relay clears and submits it; the fresh session starts this
   loop at step 0 and adopts what runs.
7. **Stop** when nothing is running and nothing ready is left, after the
   reconcile. Write the Handoff in one PR, then send **one** summary: the
   decisions the sessions took, the held tickets and why, the steps only the
   person can run, the tickets waiting on a due date, and the programmes
   `relais programme next --from <repo>:<slug>` lists under
   `ready elsewhere:`, which the driver does not start: starting one is the
   person's call. Each line names the
   ticket by its `# ` name, its file (`docs/programmes/<slug>/<id>.md`),
   and the exact command or edit the person runs. End with exactly one
   closing line: work left for the person → ``safe to /clear; next: `resume <repo> <slug> drive: <ticket ids>` ``; only
   tickets not yet due → `safe to /clear; parked: next due <date>`; the
   map done → none. With the map done, set `status = "done"` in the
   driver's last Handoff PR and keep the map's `approved` date. A map with
   no front matter has none: write `approved` as the date of the map's first
   commit (`git log --diff-filter=A --format=%as -- <map dir>/map.md`), so
   the block passes `relais programme check`.

### The ticket protocol

What each ticket session does, by the ticket's type. `relais programme
launch` builds its brief from this section:

- **research**: the session runs the inspect run and lands its Resolution
  with `status = "closed"` and a `gist:` line in its Resolution, in its own
  PR, by the code protocol below with no plan: the launcher prints only the
  session's last line, so the Resolution text cannot travel back. The driver
  then runs step 1, so the dependents start in this drive.
- **a code or config change**: the session runs the whole `worktree-task`
  loop itself, in its own transcript, and reports only at the end. The claim
  was handed to it: it runs `relais programme claim <slug> <id> --dir <map
  dir>` again at each commit on the ticket, which refreshes it:
  1. starts `worktree-task` on `prog/<slug>/<id>` and writes the plan as
     `docs/plans/<date>-<slug>.md`, without plan mode, with
     `ticket: <map-repo>:<slug>/<id>` in its front matter. When that
     branch already exists (a relaunch after a dead session), it continues
     in the branch's worktree (`git worktree list`) instead of a new one; with
     none on this node, it runs `git fetch origin` and makes the worktree
     from `origin/prog/<slug>/<id>`, tracking it;
  2. runs the `plan-review` skill on that file. A `rework` that survives
     round 2 holds the ticket;
  3. lands the plan commit, implements, verifies, and writes the ticket's
     Resolution with `status = "closed"` and a `gist: <one line>` line, and
     edits no map file (on relais newer than v0.99.0, see Who writes the map),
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
     precise, its follow-ups, and anything now outside the Destination.

  A **size handoff** (worktree-task's size boundary, a ticket's own
  `## Handoff`) is always pushed: after committing it, the session runs
  `git push origin prog/<slug>/<id>` (through `amont land` when the push
  gate asks for it), no PR. A session cannot tell which node relaunches the
  ticket, and an unpushed branch is invisible to any node but its own; the
  push costs one commit. `relais programme frontier` and `launch` already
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
  a physical step, or when a rework survives its delta. Its dependents wait;
  the rest of the map runs. A UI ticket is not held for a preview: the
  person's approval of the programme covers it, and it ships with the guide
  and screenshots in its pull request (ADR-0098).

### Who writes the map

A ticket agent writes only its ticket file: the Decisions list is built by
`relais programme show` from the closed tickets' Resolutions (their
`gist:` line, else the first line after `decided-by:`), so sibling closures
do not conflict in the map. This needs a relais newer than v0.99.0: an
older `check` still asks for a `(<id>.md)` line under Decisions so far, and
the agent adds it. A map's hand-written lines stay valid and are listed
under Map notes. The driver writes
every other section. It **reconciles** each report in its own worktree:
new tickets for the follow-ups, clarified fog removed from Not yet
specified, tickets past the Destination ruled out with their dependents
updated. A new ticket within the Destination runs in this drive, at most 5
per drive; the rest are filed and listed in the summary. Then
`relais programme check <dir>` exits 0, and step 1 runs again. An empty
frontier does not end the drive while fog or follow-ups are unfiled:
fog that stays unresolved is held or ruled out of scope, with its reason.

## Abandon a programme

Refuse while a claim on its tickets is live: release it first. Then set
`status = "abandoned"` in the map's front matter, write why in `## Handoff`,
and delete its `prog/` branches only once their merged or pushed work is
confirmed.
