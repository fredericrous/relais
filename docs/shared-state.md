# Shared state

greenlift keeps one ledger per node. A few things cannot be per node once
several nodes run work: the machine's trust and spending settings, the
daily spend cap, coordinator seats, the claims on programme tickets and
successor intents, decision answers, the learned registry's active pointer,
the schema version, the append-only rows other nodes read, and the rows a
fleet of ticks shares ([below](#fleet-rows)). The
`greenlift::shared_state` module names those operations as one trait,
`SharedState`. Everything else stays on the node.

## Implementations

| `machine.toml` | Implementation | What it does |
|---|---|---|
| no `shared_state` key, or `shared_state = "local"` | `LocalState` | Today's behaviour: the file, then the node's ledger, claim files and the registry's pointer files decide (greenlift writes them in `shared_state::node`). Seats are always granted, the spend slice is unbounded, publish is a no-op and the node is always online. |
| `shared_state = "external"` | a closed client a private build registers | Talks to a shared primary. A public build has no client, so it refuses (below). |

`shared_state` is a top-level key. Any other value is an invalid
`machine.toml`. A greenlift older than the release that added the key refuses a
file that sets it (`deny_unknown_fields`), so remove the key before going
back to an older greenlift.

## Under a task grant

A launcher that runs greenlift under a task grant sets
`GREENLIFT_TASK_SCOPE` to the grant's scope. With `shared_state =
"external"` and a non-empty value, every ticket claim, renew and hand-over,
every coordinator seat and every unmanaged spend booking is held as
`task:<scope>` instead of as the session or the node. The primary admits the
grant's scope alone, so a refusal as forbidden prints the holder sent and
the variable's value, or `unset`. Claim files and the rows still name the
session and the node. Unset, empty or under `local`, nothing changes. The
coordinator reads the variable when it starts: after changing it, run
`greenlift coordinator stop`.

- A task never releases its ticket hold: not at session end, on `greenlift
  programme release`, after a claim the claim file or a row refuses, or in a
  hand-over or its withdrawal. The launcher or the TTL ends it. Claim files
  are deleted and row changes written as without a task.
- A task's fleet view is partial: the primary shows it the row of its own
  ticket alone.
- Successor intents, decision answers and the registry pointer stay refused
  to a task.

## Which commands go through it

| Operation | Where |
|---|---|
| machine settings | every command that reads them through the CLI's `load_machine` (`greenlift run`, `trust`, `plan`, `replay`, `learn`, ...), the recipe tuning bounds, the `[pricing]` table, the hook's admission settings, `greenlift native router-state` and `router-observe` |
| programme ticket claim | `greenlift programme claim` |
| ticket hand-over to the launched session | `greenlift programme launch`, `greenlift programme relaunch` |
| ticket release | `greenlift programme release`, and every other path that deletes a claim file (a failed launch, a pause, a signal) |
| node beats, ticket rows and lease renewal | `greenlift programme drive`, `greenlift programme tick` (below) |
| a session's work holds renewed or given back | `greenlift programme claim` (renew), the hook on a resumed `SessionStart` (renew) and on `SessionEnd` (give back) |
| successor intent claim and release | `greenlift run --intent` |
| decision answer, with or without a successor intent | `greenlift decide` (every answer that closes a decision: approve, reject, revise, `salvaged` and the others) |
| registry pointer read, swap and rollback | `greenlift promote`, `greenlift rollback`, and `greenlift learn cycle`'s automatic promote and rollback |
| daily spend ceiling check | `greenlift run`, `greenlift dataset replay` (through `RunConfig::shared_state`) |
| the runner's widen and timed-out settles | `greenlift run`, `greenlift dataset replay` |
| a run's own spend when no coordinator settles it | `greenlift run`, `greenlift dataset replay` (through `node::book_unmanaged_spend`) |
| coordinator seats and their spend reservations | `greenlift coordinator daemon` (below) |

The ceiling check reads the global counter when the implementation keeps
one, and this node's ledger when it does not (`LocalState`). Every settle
feeds the counter: the coordinator's (below), a run's own when no
coordinator settles it (a seat of its own, `settle:<dispatch>`, a
reservation for zero and a settle at the cost; a failure is a
`shared_spend_not_booked` decision and one line, not queued), a dispatch
whose reserve failed after launch (booked on the next reconcile tick) and
the settles that waited for the primary (kept in `seat-settles.json` beside
the ledger, below). The ledger is no longer a floor: if a UTC day's counter
falls more than 5% below the ledger sum over dispatches with a known cost
(cutover day excluded; the ledger sum comes from the external-client
work, nothing here aggregates the nodes' ledgers), put `max(global, local)`
back in `node::daily_spent`. What still misses the counter, named on purpose
(an-t28), each with its ceiling:

- a settle the primary refuses (dropped with a line: a retry repeats the
  refusal) and one that waited more than 24 h or beyond the newest 500
  (dropped with one line for the pass, the count and the dollars). Both
  lines end `(dropped_micros=<n>)`, a fixed token the 5% check sums per UTC
  day to add the dropped spend back. Ceiling: a conforming primary never
  refuses a settle (conformance `a_late_settle_is_never_refused`), so a
  refusal is 0; the caps drop only what waited a day or overflowed 500;
- a run whose `gate.settle` failed: the runner tries once more, after a
  pause of about 1 s (jittered by the dispatch id), when the coordinator
  did not answer (`Unavailable`; a refusal is an answer and is not
  retried), which a settle applied but whose answer was lost answers
  without booking twice. A retry answered `Unknown` cannot tell that case
  from a coordinator that forgot the dispatch, so the run writes a
  `gate_settle_unconfirmed` decision and one line. A first settle answered
  `Unknown` is an answer: it is not asked again and books nothing, but the
  coordinator has no such dispatch (it restarted, or its lease lapsed and its
  sweep forgot the entry), so the run writes a `gate_settle_unknown_first`
  decision and one line (an-t38); a retry's `Unknown` stays the only
  `gate_settle_unconfirmed`. Neither line carries `dropped_micros=`, and
  `greenlift counter` reads neither: it reads `coordinator.log` and the ledger,
  and a run's decisions and stderr are in neither, so the check keeps saying
  `short` by that cost. Ceiling: cost minus reservation when the lease lapsed
  (the sweep booked the reservation), the whole cost when the coordinator
  restarted, per such run. A settle not taken leaves the coordinator to
  settle it unknown when its lease lapses, so the counter holds its
  reservation, not its cost, and the run writes a `gate_settle_failed`
  decision and one line. Ceiling: cost minus reservation, per such run;
- a run's own settle when the primary is unreachable or refuses its seat;
- a crash between taking the journal and the first write of the file;
- an agent a hook admitted under `on_coordinator_unreachable = carry_on` with
  no daemon: it has no dispatch, so greenlift meters it nowhere (neither ledger
  nor counter), which leaves the counter-versus-ledger check unskewed;
  booking it to the counter alone would lift the counter and hide an
  undercount elsewhere. A hook-admitted agent books its reservation even
  with a daemon (a hook payload carries no usage), and
  `dispatch_reserve_micros` defaults to 0, so there is no figure to book.
  Ceiling: $0 on the counter, unbounded in real cost, and the daily
  ceiling misses it. The hook journal marks each one: a `PreToolUse` on the
  Agent tool with `decision: silent` and `coordinator_debug: null`. Pinned
  by `a_carry_on_spawn_with_no_coordinator_is_metered_nowhere`;
- the cutover day: the counter starts when it is first fed.

A shared read that fails stops the run before dispatch.

Not routed yet, so under `external` they still read the node's own files:
the daemon's read of its limits in `cli/coordinator.rs`; and `greenlift
doctor`, which checks the file itself.
`runner/attempt.rs`, `holdout.rs`, `cli/recipe.rs` and the pricing
preflight only name the file in a message. `announce_schema`, `publish`,
`queued` and `mode` have no caller yet: nothing publishes today.

Every write of the registry's pointer files goes through
`node::swap_registry_pointer` or `node::roll_back_registry`, under one
flock beside the pointers (`.pointer.lock`): it is taken before the
pointers are read and held across the shared compare-and-set and the local
write, so a promote and a rollback judged against the same artifact cannot
both land. The wait is bounded (2 s); a lock still held is refused, and
nothing changes. A shared pointer that names an artifact this node's
pointer does not (a promote that stopped between its two halves) is made
active here first, with one stderr note, when the node holds that artifact
and its evidence checks; otherwise the operation is refused with a sentence
that names it and says why (exit 3 from `greenlift promote` and `greenlift
rollback`, a note in the learning cycle): nothing run on this node moves
past it until the artifact is stored here or another node moves the
shared pointer. A failure to read the node's own artifact files is that
error, not a refusal.

## Fleet rows

The ticks of several nodes (ADR-0122) share a record on each programme
ticket and event, each node's beat, each node's spend per day, and one
control row. The claim, launch, release, drive and tick commands use the ticket
rows and the node beats ([below](#tickets-under-a-shared-primary)), and the spend
and control rows are in use too ([below](#one-switch-and-one-ceiling)); no
greenlift command calls the event methods yet. `LocalState` answers `Shared::NodeDecides` (`claim_event`:
`TicketAnswer::NodeDecides`) to every one and keeps nothing. A primary
stores and fences; which state may follow which is the tick's rule. An
unreachable primary is `Unreachable` on every call, reads included: nothing
is answered from a cache. All ten methods are required, so a client that
lacks one does not compile.

| Method | Answers | Rule |
|---|---|---|
| `resume(lease)` | the lease at the current epoch | below |
| `claim_event(request)` | `TicketAnswer` | `claim_ticket`'s rule on `ResourceId::Event { repo_key, slug, key }`, for 30 minutes; `release_ticket` gives it back, `resume` extends it, `renew_tickets` and `release_tickets` leave it alone |
| `write_fleet_row(lease, record)` | nothing | replaces the record; a lease that is not current is `LeaseLost` and changes nothing; a seat or intent lease is `Refused` |
| `fleet_rows(repo_key, slug)` | the rows and the primary's `now` | the programme's tickets and events that have a lease or a record, in byte order of the resource (events before tickets) |
| `beat_node(beat)` | nothing | replaces the node's beat, stamped by the primary's clock |
| `fleet_nodes()` | every node's last beat and `now` | |
| `record_day_spend(node, day, spent)` | what is kept | keeps the larger of the stored and the given |
| `fleet_day_spend(day)` | one figure per node | sorted by node |
| `fleet_control()` | revision and settings | revision 0 and all empty when never written |
| `swap_fleet_control(expected, settings)` | the next revision | writes when the revision still is `expected`; else `CasConflict` naming both |

A `/` in a slug, ticket id or event key is `Refused` (by `fleet_rows`,
`claim_event` and `write_fleet_row`). A `UtcDay` is built only by parsing
`YYYY-MM-DD`.

A row is attached to the ticket's lease, not to a second one: holder, epoch
and expiry are the lease's. `hold` is `None` once released and stays when the
hold merely lapsed, so a takeover sees who had it. `written` is `None` for a
row claimed and not yet written, and its `state_since` moves only when the
record's `state` changes. A tick reads `fleet_rows` first, claims only a row it means to start or fold, reads it again under its lease, and
gives the lease back if it changed. It never claims just to read: that ends
the previous holder's `resume`.

**`resume`** extends a hold by its full TTL when the row's current holder is
the lease's holder, it is not released, and no other holder has had it since
the lease's epoch; it answers the row's current epoch. A holder's own
re-claim bumps the epoch without losing the hold, and a lapsed hold nobody
took is resumed. So is a row its holder released and then claimed again, with
no other holder in between: the lease from before the release answers the new
epoch. Taken over, taken over and released, or released by its own holder and
not claimed again is `LeaseLost`. A seat or intent is `Refused`. `write_fleet_row` may
answer `LeaseLost` only because of such a re-claim: resume and write again.
Only `resume`'s `LeaseLost` means the hold is lost.

**`repo_key` must be equal on every node.** The shared rows take any string,
and `claim::repo_key` hashes the checkout's local path, so two hosts would
give one ticket two keys: the caller passes a key that is the same
everywhere.

**A primary may drop a finished ticket's record.** Once a programme's leases,
records and their audit pass 1 MB, a `fleet_rows` read first drops the record of
each ticket that has been `Folded` for a day, has no live hold, and whose
`report` starts with the word `DONE`, with its older audit (the newest row
stays, and all of it when an event or a seat shares the resource). An intent that
shares the resource keeps its own audit (`claim_intent`, `release_intent`) but does
not keep the ticket's. A resource name longer than 1,000 bytes keeps all its audit.
The ticket stays in the answer with `written: None`, like a row claimed and not
written, and its lease is untouched, so `resume` answers as before. An event's
record is never dropped: its `Folded` is the only mark that the event was judged.
The tick that writes `Folded` therefore keeps the ticket's report, and a successful
one starts with the bare word `DONE`, with no markdown around it: the primary
deletes by that word, and a report in any other form stays for ever.

**A primary may drop old audit.** The private primary deletes an audit row that
names no ticket or event (a read, a beat, a day's spend, a seat, an intent, a
refusal, a holder's sweep) once it is more than 7 days old, and keeps the newest of
each operation and outcome. The lease audit of a resource with a ticket or an event
lease stays, a seat sharing that name included. No answer is built from what it drops:
the switch, the ceiling, spend and `resume` each have their own table.

**Upgrade every node first.** `greenlift programme holders` prints an event
hold as kind `event`, which an older greenlift cannot decode: every node runs
v0.124.0 before the first `claim_event`. The same holds for a decision grant,
kind `decision`: every node upgrades before a primary reports one.

## Tickets under a shared primary

This is what two ticks that share a primary do so that each ready ticket starts
once (ADR-0122). It all depends on the shared state answering `Shared::Shared`:
under `shared_state = "local"` none of these steps runs and no output changes.
Diagnostics go to stderr, so `--format json` stays one document.

- **One key.** A ticket is keyed on the primary by `<owner>:<name>` of the map
  repository's `origin`, in lower case, whatever the URL's form, user, port or
  host. Claim files, launch records and drive directories keep the local path
  key. A repository whose `origin` does not parse is refused, with
  `next: git -C <path> remote set-url origin <url>`. `programme holders` names
  claim files by the shared key, so they merge with the primary's rows.
- **Beat.** Each map's pass, the start walk and the finish write this node's
  beat. A cluster host offers its free cluster seats (read once a drive, less
  the drive's own starts) and the repositories of `[drive.cluster]`; a Mac
  offers 0 and none. A stopped drive does not beat, and one under the disk floor
  offers 0.
- **Unread primary.** Each call of the drive has a deadline. An error or a
  missed deadline, of the kill switch too, makes `drive` and `tick` start,
  resume and fold nothing, and exit 3 unless something else already failed;
  the tick also skips the watch's resume and the stranded pass. The tick says it
  once per outage and appends `primary_unread` to `events.jsonl`, then
  `primary_read` when the primary answers again. A hand drive and a dry run say
  it every time. Running sessions go on.
- **Renewal.** A pass resumes the lease of each session it finds running. A row
  nobody holds, or whose hold lapsed, is claimed for the session and written. A
  row another holder (a session, or a `task:<scope>`) has a live hold on is
  said, `lease lost <slug> <id>: the row names <session>; two sessions may be
  on it` (the tick and a drive run by hand each say it, with its `next:` line,
  once per ticket, holder and named node); the renewal itself stops no process;
  the **Fence** below says which lost sessions are sent SIGTERM and which are
  only warned. A
  row that names a session another node launched
  is said the same way, held or not, and the pass gives back any hold it resumed
  there; `greenlift programme holders` may list nothing for the ticket when that
  session holds no lease, so the `next:` line names the node to drive the map on
  instead. A drive that lost the ticket before its rows named the node says the
  notice once more, with the node. A drive run by hand keeps its own record, so
  it still shows, once, a line the tick already printed, and the tick does not
  repeat a line a hand drive showed. A renewed or claimed lease forgets both. A session holding no lease on such a row is
  said lost without a claim, so its node's later passes never hold the row while the
  session it names renews. A paused map
  renews nothing. A later pass gives back the hold of an ended session, with or
  without its claim file. When that release fails (it exits non-zero, does not
  answer, or exits 0 warning that the hold was not given back), the pass says
  `could not release <id>: <why>` and keeps the live hold: the ticket counts
  as running, so nothing is claimed or launched for it and no event is made of
  the session's end. The next pass tries again, until the release works or the
  hold lapses.
- **What may start.** A ticket whose row has a live hold, or names a session
  another node launched (held or not), does not start here. The second is said
  `<slug> <id> is on <node>`, or `is running on <node>` while the hold is live:
  that session's report is on that node alone.
- **Whose ticket.** A drive starts on its own host's seats only. macOS is the
  Mac host; any other system is the cluster host.
  - The cluster host starts a ticket in the cluster or not at all: the ticket is
    eligible there, has had no failed cluster start today and a seat is free.
  - The Mac host starts on the Mac. It leaves a ticket to a peer
    (`left <id> to <node>`) when the peer's beat is at most 180 s old by the
    primary's clock, the ticket is eligible there (`place` is not `mac`, one
    repository, which the peer serves), no cluster start of it failed today and
    its row names no session of this node. All maps' tickets consume each peer's
    free seats once, in the walk's order.
- **Claim.** `programme claim` takes the lease, reads the row under it, and
  gives it back when the row names a session another node launched. A refusal by
  the primary names the holder or node and does not offer `--steal`.
- **Hand-over.** `programme launch` releases the driver's lease, claims for the
  session, checks the row again and writes node, session, how it was launched
  and `running`. A peer that claims or ran the ticket in between wins, and
  nothing is started. A primary that does not answer within 5 s starts nothing:
  the launch tells the call to stop, claims the ticket for the session again so
  that a write already on its way is refused, clears the session from the row if
  it is there, and says so in one warning. Another holder's ticket is left alone.
  When the primary answers neither, the warning says the row may still name the
  session until this node starts the ticket again.
- **Release.** Every path that deletes a claim file gives the lease back, except
  a drive whose takeover claim reached its wall and keeps the hold (see
  Takeover): it deletes its own claim file and nothing shared. When
  the primary cannot take it, one warning says the hold ends by itself; when the
  row was to stop naming the session, it also says the ticket stays with this
  node until this node starts it again. A release that changes nothing on the
  row does not extend a live hold before giving it back, so a failed one does
  not postpone the lapse. A lapsed hold nobody took is resumed and then given
  back, so that a peer does not take an ended session's ticket over; when that
  give-back fails, the hold lasts one more lease. A hold the same session
  claimed again since the row was read is left as it is and the release is
  refused as lost; a claim landing between the row read that follows that
  refusal and the resume is refused too, but may have its expiry extended. When
  that read or the resume fails, the release fails with its error and a lapsed
  hold is left as it is.
- **Failed cluster start.** The day is written on the row and its session
  cleared before the lease is released, when the launcher cannot be spawned and
  when no actor started; a later pass writes it if that write failed. The
  cluster host skips the ticket until the next UTC day, and the Mac may take it
  at once.
- **Takeover.** A tick launch's lease that lapses (30 minutes with no renewal)
  is open to a peer that can run the ticket: its claim is granted at a higher
  epoch, the row stops naming the old session, and the claim says
  `<slug> <id> taken over from <node> (<session>): its lease lapsed`. The new
  session starts from `origin/prog/<slug>/<id>`, or from the base when nothing
  was pushed. A ticket with a pushed branch is in flight, so `programme frontier`
  never lists it: the pass takes it from the parked branches, ahead of new work
  and with no stranded event, unless its branch is merged, it is due later, it
  has an open blocker, an unmet wait or a hold, or an event run of this node is
  on it. The drive prints the claim's line on stderr. A parked branch whose row
  says `running`, names no session and has no live hold joins them the same
  way, whichever node the row names: its start never ran, as when a takeover's
  launch fails. It is then tried again at the next pass, not after 24 hours,
  and a retry that fails again leaves the map's other tickets to start. A
  cluster launcher that cannot spawn leaves the day's failed start on the row,
  so only the Mac retries before the next UTC day. A hand launch's lease is
  left alone until 8 hours after its last
  renewal. Whether a row is open is judged on the row read before the claim, so
  a peer refused there changes neither its epoch nor its hold. A drive whose
  claim on such a row reaches its wall reads the row back before releasing: the
  claim was granted when the hold is the pass's and the epoch is one above the
  pass's read. When the claim was killed before it cleared the old session, the
  drive resumes that grant at the same epoch and clears the session itself, so
  the release leaves the ticket startable rather than barred on every node by a
  session nothing runs, and says the line above. When the primary refuses that
  clear it says `<slug> <id> was not taken over: the row still names <node>
  (<session>): the clear could not be finished: <error>`, and when the clear
  does not answer, `<slug> <id> may have been taken over from <node>
  (<session>): the clear did not answer`; either way the pass keeps the hold
  rather than release it, so it lapses and the row is open to a takeover again
  (a hand-launched row 8 hours after the claim, as for any hand lease).
  A row that changed hands before the clear is said nothing of. A claim whose
  own clear fails keeps its hold the same way. When the row cannot be read, it says
  `<slug> <id> may have been taken over from <node> (<session>): the claim did
  not answer and the primary was not read`, and keeps any hold the claim took
  until it lapses. Whenever the drive keeps the hold it deletes this pass's
  claim file.
- **Fence.** The old session is stopped four ways:
  - the first thing each pass does is resume this node's running sessions. One
    answered lost whose own process is alive is marked `fenced-<session>` in the
    drive's directory, then sent SIGTERM once: `lease lost <slug> <id>: stopped
    <session> (pid <pid>); <node> holds the ticket`. One with, or maybe with, a
    terminal is only warned (`... has or may have a terminal; it was not
    stopped`, then `next: end that session; <node> holds the ticket`); one whose
    marker cannot be written is not signalled. `could not stop` and `fence marker
    could not be written` are retried each pass but said once per holder and named
    node. A session whose fence marker is there (stopped, already ended, or not
    this user's to signal) is not said again, by a drive run by hand either;
  - the plugin's `tool.call` hook, in a session `programme launch` started,
    runs `greenlift native lease-fence` when 30 minutes of wall clock have passed
    since the last confirmed renewal. It denies the call on exit 26 (lost) and,
    for a tick launch, 27 (the primary did not answer within 5 s), and toasts on
    28 (lost, and the process has a terminal or its terminal cannot be read; a
    hand launch whose process is gone answers 28 too);
  - the report of a fenced session, or of one whose row names another node's
    session, makes no event, and its branch is not pushed: `report of <session>
    refused: <id> is on <node>; its commits stay unpushed on local branch
    prog/<slug>/<id>`, or, when the checkout lacks that branch, `this checkout holds no local branch for it, so nothing is left unpushed here`, or, when git cannot say, `this checkout could not be read (<why>), so any commits on local branch prog/<slug>/<id> may stay unpushed`. The tick and a drive run by hand each say it once per
    session, and once more when another node is first named; a drive run by hand
    still shows, once, a line the tick already printed, and the tick does not
    repeat a line a hand drive showed. The stranded pass holds that branch too;
  - no step force-pushes a `prog/` branch: under a shared primary the stranded
    pass does not rebase one and holds it for its next session (`a prog/ branch
    is never force-pushed; its next session merges the base into it`).
- **Dry run.** `--dry-run` reads the primary and says what is skipped and why,
  including `would take over <slug> <id> from <node>` and `would refuse report
  of <session>`. It writes no beat, lease, row, marker or event, and sends no
  signal.

## One switch and one ceiling

Under `external`, `shared_state::switch` makes the control row the one kill switch
and the one daily ceiling. Under `local` it calls nothing.

- **Mirror.** `stop.json` mirrors the row's stop with `shared: true`, so each reader of
  the file sees it; `lifted.json` mirrors the row's lift for today. The start gates (`programme
  watch`, `drive`, `launch`, `relaunch`) read the row and settle the files; a dry run only
  reads. A stop with `shared` false was made on this node alone, and only this node's
  `start` lifts it.
- **Unread.** Each call has 3 s. A gate with no answer starts nothing, says `shared
  switch unread` and writes no file. Within one drive it is asked once.
- **No call under the lock.** `orchestrator/lock` is never held across a call, so a
  person's `stop` does not wait on the network. A file is settled only when it has not changed
  since before the read.
- **Swaps.** `stop`, `start` and a trip change their own fields of the row they read, and on a
  conflict read and judge again, 3 times at most. A `start` never clears a stop newer than the one
  it read.
- **Spend.** Each acting watch records its node's day spend, sessions in actors included, and
  the sum over the nodes is what the budget steps and the trip judge. A node asleep keeps its
  last figure. When the primary does not answer there is no step and no trip; a trip whose
  swap is not confirmed holds that pass's resumes and is judged again at the next tick.
- **The figure in force** is today's lift's ceiling, else the row's standing ceiling, else the
  node's own budget. `start --ceiling-micros <n> --every-day` sets the standing one. The first
  billed tick whose environment states a budget fills an empty one; no tick changes it after, and
  a node whose stated budget differs warns once a day.
- **A raised figure.** A node records the figure its day's step was judged against. When the
  row's figure is above it (today's lift, else the standing ceiling; on subscription spend the
  lift only), the node's next tick measures the step again, so one node's raise lifts every
  node's downshift. A figure from a node's own environment never counts as a raise.
- **A ceiling changed mid-tick.** A tick reads the row before it takes the node's lock, since no
  call to the primary is made under it. When `start --every-day` on the same node changes the
  standing ceiling in between, that pass judges the old figure and the next tick corrects the
  step. After a lowering the tick says `budget step: downshift -> normal (USD … of <old>, was
  <new>)`, and the next one appends the `warn` and `downshift` events again. After a raise the
  running tick may append those events again, and the next one lowers the step. Nothing needs
  doing: the spend stop always uses the new ceiling, but a session launched in that pass keeps
  its model until it ends. The lag is kept on purpose; a ceiling for today only does not have it.
- **Billed or not.** Only a node whose spend is billed trips. A subscription node records
  its priced spend, which counts in the sum, and obeys the stop: give every node the same
  `GREENLIFT_ORCHESTRATOR_SPEND`.
- **The page.** `kill_switch_tripped` is appended before the trip's first swap, so a crash repeats a
  page and never loses one. A node that only mirrors a stop appends none.

## Settings writes

Every write of the machine settings goes through
`SharedState::write_settings(writer, edit)` (an-t20): `greenlift trust grant`
(both scopes), the learning envelope and its off switch, the routing
envelope and its off switch, and the installer's two "record when absent"
writes. `SettingsEdit` names the write in plain values and `SettingsWrite`
says whether the settings changed and whether an off edit removed a grant.
The trait owns the whole write, not a shared half before a local one: the
readers read the shared settings through `machine_settings`, so a node
that wrote its own file would write one nobody reads.

Only an operator principal may write (an-t12: a pod never changes trust or
the settings' authority, and a node's certificate does not make it the
person). A `Node` or `Task` writer is `SharedStateError::Refused` with
nothing changed, on `LocalState` too; `conformance::run_settings_writes`
holds a client to it. The CLI writes as `Principal::operator($USER)`.
`LocalState` makes the same locked, atomic edit as before (comments and
mode kept, a 10 s lock wait). Under `external` with no client linked these
commands exit 3 instead of writing the file. The path-based writers in
`trust.rs`, `learn/envelope.rs` and `router/mod.rs` are crate-private, so a
caller outside `LocalState` cannot reach the file.

## Coordinator seats

The coordinator daemon builds the implementation once at start (an
`external` without a client refuses it with exit 3 before anything is
bound) and holds it in a seat book. The admission queue still decides who
gets a seat on this node; the book mirrors that decision into the shared
state:

- An agent dispatch (`model_work`) that holds a seat holds a shared seat
  (`acquire_seat`, every acquire bumps the epoch) and a reservation of its
  `reserve_micros` under it (`reserve_spend`). Local classes (heavy checks,
  indexing, training) bound this machine only and take no shared seat.
- The book follows the admission state after every request that can change
  it and on every reconcile tick (15 s): a freed seat is released, a settle
  is booked (`settle_spend`, at the spend reported, or at the reservation
  when usage is unknown), a dispatch that leaves without a settle (withdrawn,
  never claimed) settles its reservation at zero. A request takes only
  the seat it asks for; other new seats (a dispatch drained from the
  queue, an adopted one) are taken at the next tick or at their own poll.
  Once a pass finds the primary unreachable it makes no more shared calls:
  the waiting settles, the freed seats not yet tried (which keep their
  tokens) and the new seats are tried again at the next sync, so a request
  served while the primary is down pays for one failed call, not one per
  seat.
- Each tick renews every held seat. A seat found `lease_lost` is not taken
  again: its work in flight finishes and its reservation settles as a
  true-up.
- A grant whose shared seat or reservation is refused, or whose primary is
  unreachable, is answered `Queued`: the runner and the hook poll it within
  their admission wait, and each poll asks the shared state again. A
  reservation the task grant's budget cannot cover is answered `Refused
  (budget_exceeded)`, ``the task grant's budget on the shared primary does
  not cover this run: it reserves $<n>, $<m> is left; ask the primary's
  operator to send `register_grant` again for the same grantee, scope and
  ticket with a larger `budget_micros`, or wait for open reservations to
  settle, then retry``. When nothing is left it says `is used up` in place
  of the amounts. The daemon's stderr says `seat <dispatch>: the shared
  state refused the reservation (<cause>); ` and the same remedy. A dispatch
  already running keeps its seat when its reservation fails; its spend is
  booked to the counter when it settles
  (no reservation: a reservation for zero is made under its seat, or under
  a seat `settle:<dispatch>` when it has lost its own or its grant's budget
  is spent (it then keeps its own seat until the dispatch is freed), then
  the settle books the full amount; only on the reconcile tick, so one
  request makes a bounded number of shared calls).
- The daemon's stderr carries one line per change, never the lease token:
  `seat <dispatch>: the shared state did not grant the seat (<cause>); this
  run waits and asks again; if it lasts, ask the primary's operator to
  check it (`greenlift counter` shows this node's side; no greenlift command reads the primary itself)`, then
  `seat <dispatch>: shared seat granted`; `renew`, `release`, `reserve` and
  `settle` failures likewise. A settle the primary refuses (`Refused`) is
  dropped with one line: `seat <dispatch>: booking the spend of $<x> was
  not accepted: <error>; dropped, the shared counter is short by $<x>; if
  it repeats, ask the primary's operator to check it (`greenlift counter` shows this node's side; no greenlift command reads the primary itself) (dropped_micros=<n>)`. Any other
  settle failure is kept and retried. A settle waiting more than 24 h, or
  beyond the newest 500, is dropped with one line for the whole pass
  (`seat settles: dropped <n> waiting settle(s) (oldest dispatch:
  <dispatch>); the shared counter is short by $<x> (`greenlift counter` shows this node's side; no greenlift command reads the primary itself) (dropped_micros=<n>)`). Where these lines are
  written is below (an-t31).
- The holder is `Principal::node(<host name>)`, so two nodes never share
  one; under `external` a host with no name is refused (exit 3, with the
  command that sets one). A restarted
  daemon on the same host takes its adopted seats again at a higher epoch,
  which fences the dead daemon's tokens.
- When the daemon stops (`greenlift coordinator stop`, the idle exit) every
  seat goes back; a killed daemon's seats end at their TTL. Settles waiting
  for the primary are kept in `seat-settles.json` beside the ledger (owner
  only, since the rows carry seat tokens; written when the list changes,
  never on an idle sync) and taken back at the next start. A reservation
  made for a settle is stored before the settle is sent, so a retry or a
  restart never books it twice. A file that cannot be read is renamed to
  `seat-settles.json.unreadable-<unix-secs>`, named in one line, and the
  daemon starts with an empty list; when the file cannot be moved aside
  either, nothing is kept on disk until it is fixed and the coordinator
  restarted. A single node (`LocalState`) keeps no
  counter, so it writes no file.
- `LocalState` grants every seat and reservation and books every settle, so
  a single node answers what it answered before; with no counter it queues
  nothing and writes no file.

## Where to look

- The coordinator's lines (seats, settles, drops) go to its log when it
  was started on demand (the usual case; one started by hand writes them
  to its own stderr), `coordinator.log` in the state directory beside the ledger
  (`$GREENLIFT_STATE_DIR`, else `~/.local/state/greenlift`), owner only, kept once as
  `coordinator.log.1` past 1 MiB. Search it for `seat settles: dropped`
  (a pass that dropped waiting settles) and `was not accepted` (a settle
  the primary refused); each ends `(dropped_micros=<n>)`.
- A run with no coordinator prints its line on the run's own stderr:
  `greenlift: dispatch <id>: $<x> was not booked to the shared counter`, and
  records a `shared_spend_not_booked` decision on the run.
- `greenlift counter [--days N] [--json]` reads the counter (an-t35): per UTC
  day (today included, default 7, at most 31) the counter's figure, this
  node's ledger sum, the `dropped_micros` summed from the two log files by
  the line's stamp, the settles still waiting (by the day they began to
  wait) and `short_percent`, with a `check` word. It reads and writes
  nothing; exit 0 whenever it read, a `short` day included. Under `local`
  there is no counter (`no_counter`). Waiting settles and drops are this
  node's: a drop is credited to the day it was logged, up to 24 h after the
  spend, so a day that is short while the next is over by about as much is
  `edge`, not a floor.
- The 5% check is one run: `greenlift counter --days 14 --json`, read each
  day's `check`. Restore `max(global, local)` in `node::daily_spent` when a
  day that is not the `cutover` day says `short`. `ok` is within 5%;
  `counter_above_ledger` (over 5% above) means another node feeds the
  counter or something books twice, and one node's ledger cannot judge it:
  with more than one node feeding the counter, sum each node's
  `ledger_micros`, `dropped_micros` and `waiting_micros` from its own run
  against one `counter_micros`. `log_incomplete` is a day the log was
  rotated past (one old file is kept past 1 MiB; the day of its oldest line
  counts, since the rotation took that day's earlier lines): the drops of that
  day are unknown, so there is no verdict. `waiting_unknown` is a day judged
  while `seat-settles.json` could not be read (the command says so on stderr).
  `cutover` is the first day the counter was fed, and the days before it that
  spent while the counter read 0: leave them out of the check. A run with no coordinator logs its drop
  on its own stderr, which the command does not read.
- `greenlift programme holders [--json]` lists what is held (an-t287). It
  asks the selected shared state for its `holds()` and reads this node's
  programme claim files, and merges them by (kind, resource): the primary's
  row wins and the claim file fills only the fields it left empty; a
  different holder for the same resource keeps both rows and warns
  `conflict` on stderr. Text rows are tab-separated, sorted by (kind, key):
  `kind key holder node epoch acquired renewed expires source`, `-` for an
  unknown field, RFC3339 UTC times, a header only on a terminal, `no holds`
  when empty. `source` is `primary` or `claim-file`; a claim-file row has no
  epoch and no expiry and may be stale (a claim file holds for the work-claim
  window after its last refresh). It fetches nothing, writes nothing and
  prompts nothing; a half-written claim file (or an unreadable programme
  directory) is skipped with a stderr warning and listed under `skipped`, and
  a claim of a session with an `ended/` tombstone is not listed. Holders
  match by id: a claim file knows a session, not its principal kind.
  A live decision grant is a row of kind `decision`, keyed by the run, with no
  node, epoch or renewal; its `expires` is its `acquired` plus
  `DECISION_GRANT_TTL_SECS`, and a released or lapsed grant is absent. The
  holder is the principal the primary recorded for the answer; one that
  records none names the run being answered, as a task. An answered decision
  keeps its grant until it lapses, so its row stays for up to that long after
  the answer and does not mean the answer is still pending. A primary that
  does not yet list decision grants shows none even with `complete: true`, so
  an absent `decision` row does not prove that no grant is held.
  `LocalState` keeps no grant and lists none.
  A partial view (the shared state does not list holds, answers for this
  node only, or the primary is unreachable, refuses or fails) exits 0 with a
  `greenlift: warning: local only: …` line and a `next:` line naming what to do
  on stderr. `--json` prints `{"holds":[...],"complete":bool,"partial":null|
  {"kind":"not_supported|local_only|unreachable|refused|failed","detail":
  null|"<text>"},"skipped":["<repo>/<slug>/<id>" or "<repo>/<slug> (<error>)"]}` with unix-second times
  (null when unknown); a script tells a whole list by `complete`. The primary
  is given 5 seconds. A failure exits with
  the usual table (2 usage, 3 refused by the environment, 1 operational),
  prints `greenlift: <what>` and `next: <command>` on stderr and, under
  `--json`, one `{"error","exit"}` object on stdout whose `exit` equals the
  status. A closed pipe ends quietly with exit 0.
- The command does not read the primary's slice or seats. A private build's client
  (an-t13) or the primary's operator reads them; a status command is a
  follow-up.

## The refusal

With `shared_state = "external"` and no client in the build, the routed
commands print one line on stderr and exit 3 (`Blocked`), with nothing on
stdout without `--json` (with it, the error object, below):

```
greenlift: machine.toml <path> sets shared_state = "external", but this greenlift build has no shared-state client; set shared_state = "local" or install the build that has one
```

Under `greenlift run --protocol`, the `done` line names it `shared_state_absent`.
`greenlift hook` keeps exiting 0 with the same answer: its claim passes run
on the claim files alone, and a resumed `SessionStart` or a `SessionEnd`
adds one stderr line, `greenlift: shared claims skipped, the local claims were
updated: ` followed by the line above. Its admission settings are read from
`machine.toml` as before. With a client, the hook waits at most 1 s for
the shared half of a claim pass, then goes on with the claim files; a hold
it could not renew or give back ends by its TTL.
`greenlift doctor` adds a failing `shared_state` finding with the same text.

Every routed command follows one stream rule (`cli::decision_record::refusal_streams`,
an-t31): stdout carries what the command did, its result sentence or, under
`--json`, exactly one object; stderr carries every refusal, warning and
failure as one line, under `--json` too; the exit code agrees with both.
A refusal reads `greenlift <command>: …`, an error such as the one above
`greenlift: …`.

The `--json` error contract (an-t32): a failure under `--json`, refusal or
not, is always the one `{"error","exit"}` object on stdout, with the same
message as the stderr line (minus its prefix), so a JSON consumer parses
stdout and never meets an empty one. Without `--json` stdout stays empty.
It holds for `decide`, `feedback`, `report`, `report runs` (f58), `learn cycle`,
`doctor` and `trust`; `trust`'s two stale-review refusals keep their `code`,
`current_key` and `detail` fields on the same object. Exceptions: a
command-line usage error (exit 2, before any command runs) prints nothing on
stdout; and `learn cycle --log` writes the stderr line, and a successful
`--json` result, to the log file, while a failure's object still goes to
stdout. Two commands stay off the contract on purpose (f58): `status` has no
`--json`, and `run --protocol` reports a refusal before its run started as its
own `done` line (`run: null` and a `code`), the plugin's wire, so one failure
never has two shapes on one stream.

A reader that closes stdout early (`| head`) is not a failure: the `--json`
documents and objects of the commands above, `init --detect` included, go
through one writer (`cli::ctx::write_document`) that ends quietly on a closed
pipe, and the exit code still says what the command did (f58). A stdout write that fails for any
other reason may leave part of a document followed by the error object.

A `learn cycle` that did not run, and exits 0, prints one compact object under
`--json` (an-t37), so its stdout is always JSON:

```
{"outcome":"deferred","reason":"not_idle","agents":3}
{"outcome":"deferred","reason":"not_due","detail":"<why>","next_due":"<when, in words>"}
```

`not_due` wins over `not_idle` under `--if-due`. The report of a cycle that
ran has no `outcome` key (it has `action`), so a consumer branches on
`outcome`. Without `--json` the plain `deferred: not idle (<n> agents active)`
and `not due: <why>; <when>` lines are unchanged. Under `--log` the object is
one bare line in the file (a stamped line would not be JSON) and stdout and
stderr stay empty: a second exception to "stdout is never empty".

## For a closed client

- The trait is the shared half only, in plain values: no `Ledger`, claim
  store, registry, callback or borrowed request crosses it, so each call can
  go to a primary on another node as it is. greenlift keeps the node half
  (`greenlift::shared_state::node`): for each operation it asks the shared half
  first, then writes the node's ledger, claim file or pointer file, and gives
  the shared hold back once when that local step refuses. An operation with
  no shared half answers "the node decides" (`TicketAnswer::NodeDecides`,
  `Pointer::NodeDecides`, `Swap::NodeDecides`, `None` from `daily_spent`) or
  grants; that is all `LocalState` does. `node` is public only because the
  CLI is a separate binary target: a client implements the trait, never
  `node`.
- A failed give-back never hides the local answer: a refusal comes back as
  it is, with one `greenlift: the shared hold on … could not be given back`
  line on stderr, and a local error comes back as
  `NodeError::Compensation { local, release }`.
  A hold left behind ends by its TTL (tickets) or when a later claim
  replaces it (intents: `claim_intent(.., replacing)`, asked only when this
  node's own ledger saw the old run's claim and judged it abandoned). A
  promote killed between the shared swap and the local one leaves the
  shared pointer ahead of the node's; the next promote or rollback on that
  node completes it (above).
- Implement `SharedState` and give its factory to the CLI: public greenlift
  builds the implementation in one place, `cli/ctx.rs`, from
  `EXTERNAL_CLIENT` (`None` here), and a private build replaces that one
  line. Library code never builds one itself.
- Run the suite: build `greenlift` with `--features conformance` and call
  `greenlift::shared_state::conformance::run_all(make)`. It checks what both a
  single node and a primary must hold: the epoch rises on every acquire, a
  stale epoch is `lease_lost`, a late settle is never refused, a reserve
  beyond a granted slice is refused, a ticket has one holder, an intent is
  claimed once, a registry swap and a rollback compare first, a session's
  end gives back its work holds, publish replays idempotently by node and
  sequence, and a fresh state is online and empty. A primary runs
  `run_all_with_clock(make, advance)` instead: it adds the checks only a
  primary holds to (a decision grant lapses, and the [fleet rows](#fleet-rows),
  in `conformance::fleet_rows`).
- The programme claims have two session-wide operations beside the
  per-ticket ones, `renew_tickets` and `release_tickets` (every `work` hold
  of one holder, for a resumed session and a session end). The hook calls them with no
  lease in hand, so they are keyed by the holder, never fenced, and never
  refused for a hold already gone.
- The hook reads the admission settings and runs its claim passes through
  the client on every event it handles; each call it makes waits at most
  1 s (`SHARED_CLAIM_DEADLINE`), then goes on with the defaults or the
  claim files. A client that answers slowly costs every tool call that
  long, so it answers `machine_settings` from its cache (an-t10).
  `greenlift::shared_state::fake::FakeState` is the in-memory reference with a
  primary's semantics (expiry, degraded mode, a queue).
- A failure of the node's own files comes back as `node::NodeError`
  (`Shared(SharedStateError)`, `Lock`, `Ledger`, `Claim`, `Registry`,
  `Compensation`); a client returns `SharedStateError` only.
- A decision grant is exclusive and lapses. While a grant is held,
  `answer_decision` answers `DecisionGrant::HeldElsewhere` to another ask;
  an unreleased grant lapses `DECISION_GRANT_TTL_SECS` (10 minutes) after it
  was given, so an answerer that died before its ledger write does not hold
  the decision for good. `LocalState` holds none: the node's ledger decides.
  The ledger fences a late answer only within one ledger, so a client with
  several answerers adds its own fence (an-t13 owns it). A grant held
  elsewhere refuses `greenlift decide` with exit 3; `greenlift feedback` answers no
  decision and takes none. The refusal says another answer holds the
  decision and may already be recorded, on this node or another: the grant
  does not say which, and `greenlift status` reads this node's ledger only, so
  a salvage recorded on another node does not show there (an-t31; telling
  "answered" from "being answered" needs a grant answer that says so).
  `conformance::run_all_with_clock(make, advance)` runs the lapse check; a
  client whose test primary has an injectable clock must pass it, and
  `run_all` alone does not cover the lapse.
  A primary that lists its grants in `holds()` also calls
  `conformance::a_primary_lists_decision_grants(state, fixture, advance)`,
  which `run_all_with_clock` does not run.
- The trait is unstable: until a closed client consumes it, a change to it
  ships in a minor release, and the client pins the exact public version.
- `LocalState` fences seats and tickets within one instance only; fencing
  across processes and nodes is the external client's job.
- Seats: the coordinator calls each seat method from one thread at a time,
  except `renew_seat`, which runs without the book's lock; the trait has no
  timeout, so the client bounds each call (a renew pass over every held seat
  must fit the 15 s tick, inside the 90 s lease). An unsettled reservation
  must end with its seat's lease on the primary (an-t11): a daemon that dies
  before settling leaves it behind, and its successor reserves again.
- A command builds its state once and hands that instance to every step:
  `greenlift run` reads the machine settings and prices, claims and releases
  a successor intent, and runs the worker through the one it built, so a
  client that keeps per-instance state releases what it granted.
  `greenlift dataset replay` does the same for the effort bounds, the machine
  settings, the prices and the run (an-t25). Every other command builds one
  too (an-t29): `report` for its import and its routing section, `doctor`
  for its findings, `trust grant` for its read and its write, `install` for
  its two settings writes and its hooks step (only when a step needs one),
  and `learn cycle` for its settings and the registry pointers. The test
  `every_command_builds_its_shared_state_once` counts the builds per
  function in `src/cli`.
- The trait still speaks a few greenlift value types (`MachineSettings`,
  `MicroUsd`, `RunId`, `Contest`), so a client builds against one exact
  greenlift version, as an-t13's build plan pins it.
