+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# shared_state tick.rs and fake.rs get an owning feature file

## Question

The implementation reviews of PR #1543 (greenharness/greenlift) report
`crates/greenlift/src/shared_state/tick.rs` and `fake.rs` as unmapped: no
feature file owns them. Give them an owning feature file, so the feature map
reports them as covered.

## Look at

- `crates/greenlift/src/shared_state/tick.rs` and `fake.rs` in greenlift.
- The existing feature files in `features/` in greenlift, and the feature map's
  rule for an owner.

## Answer looks like

Both files have one owning feature file that names them, and the feature map
reports no unmapped file under `shared_state`.

## Resolution

gist: `features/share-state-between-nodes.md` owns `tick.rs`, `fake.rs` and every other `shared_state` file but `switch.rs`, which `work-programme-tickets` keeps; `greencrag for` reports none unmapped.

The feature has five Scenarios: `shared-state-selected`, `shared-ticket-start`, `shared-ticket-hand-over`, `shared-ticket-renewal` and `shared-client-checked`. Its Rules state what bars a start, which host takes a ticket, who wins a hand-over, what renewal and release keep, and what is given back when a step fails. Its Notes say that `fake.rs` is the in-memory primary of the conformance suite and that no shipped command reaches it.

`greencrag check` exits 1 before and after this change, with the same findings: two `code-overlap` errors on `crates/greenlift-view/src/tui` and five `after-malformed` warnings in `features/work-programme-tickets.md`. None concerns `shared_state`.

decided-by: agent (ADR-0080): one feature for the directory, not one for `tick.rs` alone; reopen: set status = "open" in docs/programmes/fleet-orchestrator/solar-turtle-shared-state-tick-rs-and-fake-rs-get-an-owning-f.md
