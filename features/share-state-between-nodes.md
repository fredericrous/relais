---
id: share-state-between-nodes
code:
  - crates/greenlift/src/shared_state/mod.rs
  - crates/greenlift/src/shared_state/tick.rs
  - crates/greenlift/src/shared_state/fleet.rs
  - crates/greenlift/src/shared_state/types.rs
  - crates/greenlift/src/shared_state/error.rs
  - crates/greenlift/src/shared_state/local.rs
  - crates/greenlift/src/shared_state/node.rs
  - crates/greenlift/src/shared_state/fake.rs
  - crates/greenlift/src/shared_state/fake_fleet.rs
  - crates/greenlift/src/shared_state/conformance.rs
  - crates/greenlift/src/shared_state/conformance/
  - crates/greenlift/tests/shared_state_cli.rs
  - crates/greenlift/tests/fleet_takeover.rs
  - crates/greenlift/src/cli/native/lease_fence.rs
  - crates/greenlift/src/cli/native.rs:LeaseFence
  - claude-plugin/hooks/lease-fence.ts
  - claude-plugin/hooks/fx.ts:launchedSession
  - claude-plugin/tests/lease-fence.test.ts
  - README.md:lease-fence
---
# Run several nodes on one shared state

## Scenarios

### shared-state-selected

**Trigger.** A person sets `shared_state` in `machine.toml`, or leaves it out.
**Outcome.** With `external` the operations nodes must agree on go to the shared primary; with `local`, or no key, this node decides alone.

### shared-ticket-start

**Trigger.** A tick on one of several nodes finds a ready ticket.
**Outcome.** The ticket starts on this node, is left to a named peer, or does not start here for a stated reason.

### shared-ticket-hand-over

**Trigger.** A launch moves a ticket's lease from the driver to the session about to start.
**Outcome.** Under a shared primary, the session holds the lease and the ticket's row names it, or nothing is started; under `local` the launch goes on with neither.

### shared-ticket-renewal

**Trigger.** A drive pass finds a session of this node running on a ticket.
**Outcome.** Under a shared primary, the session's lease is extended, or the pass says that another holder has the ticket and stops or warns the session.

### lapsed-ticket-takeover

**Trigger.** A tick finds a ticket, ready or in flight on a pushed branch, whose session on another node stopped renewing its lease.
**Outcome.** Once the lease is open to takeover, the ticket starts on this node from its pushed branch, or from the base when nothing was pushed, and the old session's node is named.

### cli:greenlift native lease-fence

**Trigger.** The plugin asks, before a tool call of a session `greenlift programme launch` started, whether the session still holds its ticket.
**Outcome.** The lease is renewed and the call runs, or the exit code says to deny the call or to warn only.

### shared-client-checked

**Trigger.** The author of a shared-state client runs the conformance suite on it.
**Outcome.** The suite fails on the first property the client breaks.

## Rules

- Under `external`, a build with no shared-state client refuses each command that goes through the shared state with exit 3 and a stderr line that names the fix, and never falls back to the node's own state.
- `greenlift doctor` reports that missing client as a failing finding.
- `greenlift hook` still exits 0 under that refusal: it updates the local claims and says that the shared ones were skipped.
- Under `local` no ticket is left to a peer or refused for one: each step answers that the node decides and changes nothing shared.
- A ticket whose row names a session another node launched does not start here unless that session's hold is open to takeover; a released hold never is.
- A hold opens to takeover, by the primary's clock, when a tick launch's lease expires (30 minutes after its last renewal), and 8 hours after a hand launch's last renewal.
- One peer takes an open ticket over: the row stops naming the old session, and a takeover whose launch then fails leaves the ticket startable at the next pass, whether or not its branch is pushed.
- A parked branch whose row records a start that never ran (this node's own failed relaunch included) is tried again at the next pass, and a failure there leaves the map's other tickets to start and counts as a hold, so a launch that always fails bounces after 3 passes; a cluster spawn that fails is retried only by the Mac before the next UTC day.
- A ticket with a pushed branch is taken over too, ahead of new work and with no stranded event, unless that branch is merged, the ticket is due later, has an open blocker, an unmet wait or a hold, or an event run of this node is on it.
- A pass that takes a ticket over names on stderr the node and the session it took it from.
- When the claim of a takeover does not answer in time, the pass reads the row back and says that the ticket was taken over, that the row still names the old session, or, when the primary cannot be read, that it may have been taken over, each with that node and session; it says nothing when the claim was not granted. A claim granted but killed before it cleared the old session has the pass clear it under that grant before the release, so the ticket can start again on any node; when that clear is refused or does not answer, the pass keeps the hold instead of releasing it, so it lapses and the row opens to a takeover again, as it does when a claim's own clear fails. When the primary cannot be read, the pass keeps any hold the claim took until it lapses too. Whenever the pass keeps the hold, it deletes its own claim file and nothing shared.
- A peer refused because the hold is not open leaves that hold as it was.
- A ticket with a live hold does not start; a lapsed hold alone does not stop it.
- The cluster host starts a ticket only when it is eligible for the cluster, none of its cluster starts failed today and a cluster seat is free.
- The Mac host leaves a ticket to a peer only when that peer's beat is at most 180 s old by the primary's clock, it has a free seat and it can run the ticket.
- Each ticket left to a peer takes one of that peer's free seats for the rest of the walk.
- The Mac host keeps a ticket that a session of this node already ran, or whose cluster start failed today.
- A peer that claims or runs the ticket during a hand-over wins, and nothing is started here.
- A hand-over whose row cannot be written starts nothing and tries once to give the session's lease back; a lease it cannot give back ends by itself.
- An abandoned hand-over writes no further record on the row, though it may still give its own hold back.
- Withdrawing an abandoned hand-over leaves no row naming the session, or says that the row may still name it.
- A drive pass writes a hold on its own record onto the node's own row, and a peer then says the ticket is held on that node; a renewal that finds the session running again writes the row as running.
- A withdrawal leaves another holder's ticket alone.
- Renewal takes back a hold that lapsed with no taker, and claims a row nobody holds.
- Renewal never takes a live hold from another holder: it reports the ticket as lost to that holder or, when the row names another node's session, to that session.
- Renewal also reports the ticket as lost when the row names another session launched on another node, held or not, and tries to give back the hold it had resumed or just claimed.
- A lost ticket whose row names another node's session is said with that node, where the map's drive is run next; when the session here is only warned, the next step said is to end that session.
- Under a shared primary, a pass renews the leases of this node's running sessions before it does anything else.
- A session that lost its ticket and runs with no terminal is sent SIGTERM once; one that has or may have a terminal, or whose fence cannot be recorded, is only warned.
- When that signal cannot be delivered the pass says why: the process is gone, this user may not signal it (the next step said is to check whose process it is), or another error, after which the next pass tries again.
- A pass that cannot identify the process of a session that lost its ticket signals nothing and says that two sessions may be on it.
- The report of a session that was fenced, or whose ticket's row names another node's session, is refused: it makes no event, its branch is not pushed, and the pass says that its commits stay on the local branch when this checkout holds that branch, that nothing is left unpushed here when it holds none, and that the checkout could not be read when git cannot say. The tick and a drive run by hand each say it once per session, and once more when another node is first named; the tick does not repeat what a hand drive said.
- The notice of a lost ticket is said once per holder and named node, by the tick and by a drive run by hand, which still shows once a notice the tick already printed, except for a session already fenced.
- In a session `greenlift programme launch` started, the plugin runs `greenlift native lease-fence` before a tool call when it neither confirmed a renewal nor warned of a lost ticket in the last 30 minutes of wall clock.
- `greenlift native lease-fence` exits 0 and prints nothing when the lease is renewed, under `local`, for a session with no launch record, and in a repository the primary has no key for.
- It exits 26 when another holder has the ticket and the session has no terminal, or is a tick launch whose process is gone; the plugin denies the tool call.
- It exits 27 when the primary fails or does not answer within 5 s for a tick launch, and the plugin denies the tool call; a hand launch goes on with exit 0.
- It exits 28 when the ticket is lost and the session has or may have a terminal, or is a hand launch whose process is gone; the plugin warns and the call runs.
- Any other exit, a check that cannot be started and one that outlives 10 s let the tool call run, and the plugin says why in one transcript line, once per session per 30 minutes for each kind of cause.
- A renewal that holds no lease on a row naming another node's session reports it lost without claiming it, so the session the row names is never told it lost the ticket because of that renewal.
- A renewal whose row cannot be written keeps the hold, and the next renewal writes the row.
- A lapsed hold of an ended session that nobody took is given back, so its finished work is not taken over; when the give-back fails after the hold was resumed, it lasts one more lease, and when the resume fails it stays lapsed.
- A release whose change to the row cannot be written keeps the hold, which ends by itself, so that a later pass can write the change.
- A release leaves a hold that its own session claimed again while the release ran, and answers that the lease was lost.
- A drive pass whose release of an ended session failed keeps the ticket as held, says so, and tries again at the next pass, without extending a live hold.
- A dry run names the takeover it would make and the report it would refuse, and does neither.
- A dry run reads an ended session's hold as the real pass would give it back, and leaves the hold on the primary.
- When the node's own write is refused after a shared grant, one attempt is made to give the shared hold back.
- A failed give-back is reported beside the local answer and never replaces it.
- Under a task grant every hold is the task's, and no give-back above releases a ticket hold: the launcher or the TTL ends it.
- The conformance suite passes on the single-node state and on an in-memory primary; the checks that need a clock or fleet rows run on a primary only.

## Notes

`fake.rs` and `fake_fleet.rs` are that in-memory primary. They are built only for tests and under the `conformance` feature, so no shipped command reaches them.

The one stop and the one daily ceiling (`shared_state/switch.rs`), the deadline and the warning of a launch's hand-over, and what the programme commands print, are in `work-programme-tickets`. `docs/shared-state.md` has the full contract.

After, per Scenario (the source of `depends_on`):

- `shared-state-selected`: -
- `shared-ticket-start`: work-programme-tickets
- `shared-ticket-hand-over`: work-programme-tickets
- `shared-ticket-renewal`: work-programme-tickets
- `lapsed-ticket-takeover`: work-programme-tickets
- `cli:greenlift native lease-fence`: work-programme-tickets
- `shared-client-checked`: -
