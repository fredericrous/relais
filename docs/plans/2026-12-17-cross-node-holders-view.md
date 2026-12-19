---
status: done
branch: prog/agents-many-nodes/an-t287-cross-node-holders-view
repos: [relais]
adrs: []
ticket: homelab:agents-many-nodes/an-t287-cross-node-holders-view
plan-id: p-01MA2D23M56354A7BAHK8G0S1A
---
# A read-only view of what every node holds

## Review panel

none — approve if a local-only view with a fabric-ready trait method is worth shipping before fabric answers.
📍 relais · 2 phases · next: Phase 1. Panel: backend, lang:rust, unix, tui, po, architect (sonnet-5-5).
**Changed by review:** merge, error-degrade and exit-code rules defined; LocalState scoped to seats and tickets; stderr notice, `--json` failure object and verification made observable.
**Verdicts:** 6 approve-with-changes in round 2; 12 carried; words 531 → 783 (×1.47); remove 0, merge 0.
📄 Full reviews: carried findings below.

## Picture

```
 relais programme holders --json
   |
   +-> SharedState::holds()
   |     +-> LocalState: epoch table, complete=false
   |     +-> FakeState: tables, complete=true
   |     +-> fabric: next pin bump, default Refused
   +-> node::local_holds(): this node's claim files
   v
 merged list, plus "local only" when complete=false
```

The command merges the trait's list with this node's claim files.

## Goal

G5: the shared-state layer lets nodes agree. Nothing can list what the primary
holds (seats, ticket claims, intents). Add a read-only list to the
`SharedState` trait, answer it on this node from the claim files and the
instance's lease table, pin it with a conformance case, and show it in one CLI
read with `--json` under the an-t32 contract (the object always on failure).
relais-fabric answers at its next pin bump: until then the default method
refuses with a named "not supported" error, so the view says plainly that it is
local only.

## Outcome

An operator or agent debugging a stuck ticket runs `relais programme holders` and sees who holds each claim, on which node, and when it was last renewed. Until relais-fabric implements the list the view says it is local only.

## Non-goals

- relais-fabric's implementation (separate private repo, next pin bump).
- Decision grants and spend reservations in the list (they hang off a run, not a lease; a follow-up).
- Any write, steal or release through the view.

## Code review

- relais: backend, lang:rust, unix (omitted: ui, ops: no UI or infra change)

## Behaviour

- `types.rs`: `Hold { kind, resource: ResourceId, holder: Principal, node: Option<String>, epoch: Option<u64>, acquired_at: Option<i64>, renewed_at: Option<i64>, expires_at: Option<i64> }` and `Holds { holds: Vec<Hold>, complete: bool }`, both `#[non_exhaustive]` and `Serialize`. `kind` is seat, ticket or intent. Times are unix seconds, as the claim store uses. A field is `None` where an implementation cannot say (a claim file has no epoch).
- `SharedState::holds(&self) -> Result<Holds, SharedStateError>`; the default returns `Refused { reason: HOLDS_UNSUPPORTED }`, a `pub const` in `shared_state`. The CLI treats only that exact reason as "not supported"; any other `Refused` or `Unreachable` is reported as itself, with local holds and `complete: false`. Only live holds are listed: released or expired ones are absent.
- `LocalState::holds`: the live entries (holder `Some`) of its epoch table, seats and granted tickets only; it keeps no expiry and records no intents. `complete = false`. `FakeState::holds`: its tables, live and unexpired, intents included, `complete = true`. The conformance case asserts seat and ticket for both, intent and expiry for `FakeState` only.
- The CLI builds a fresh `LocalState`, so its own list is empty; the claim files are its real local content. `shared_state::node::local_holds(store, now)` reads this node's programme claim files (the `greenlift_programme` claim record: holder, claimed-at, last refresh; `node` is this node's id).
- Merge: key (kind, resource, holder); the `holds()` row wins and the claim file fills only `None` fields; one line per resource.
- CLI `relais programme holders [--json]`: tab-separated rows `kind key holder node epoch acquired renewed expires`, sorted by (kind, key), no colour, `-` for unknown, times RFC3339 UTC, a header only on a terminal, `no holds` when empty. It fetches nothing, writes nothing, prompts nothing. A half-written claim file is skipped with a stderr warning. A closed pipe exits quietly.
- A partial view (`complete` false, refused or unreachable primary, an-t10) exits 0, with a cause-specific `relais: warning: local only: …` line and a `next:` line on stderr. `--json` prints `{"holds":[…],"complete":bool,"partial":null|{"kind","detail"},"skipped":[…]}`. A failure exits with the `programme status` exit table (usage 2), prints `relais: <what>` and `next: <command>` on stderr and, under `--json`, one `{"error","exit"}` object on stdout whose `exit` equals the status (an-t32). `docs/shared-state.md` states this.

## Phases

- [x] Phase 1 — types, trait method with default, Local and Fake answers, conformance case: `crates/relais/src/shared_state/types.rs`, `crates/relais/src/shared_state/mod.rs`, `crates/relais/src/shared_state/local.rs`, `crates/relais/src/shared_state/fake.rs`, `crates/relais/src/shared_state/conformance.rs`
- [x] Phase 2 — claim-file reader and the `programme holders` CLI with `--json`, tests and docs: `crates/relais/src/shared_state/node.rs`, `crates/greenlift-programme/src/programme/claim/store.rs`, `crates/relais/src/cli/programme.rs`, `crates/relais/src/cli/programme/holders.rs`, `crates/relais/tests/shared_state_cli.rs`, `docs/shared-state.md`, `changes/cross-node-holders-view.md`, `features/work-programme-tickets.md`

## Verification

Each entry: input → expected; observed on the branch, 2026-12-19.

- Conformance (Local, Fake): acquire a seat, claim a ticket (Fake also an intent) → listed with holder, epoch, expiry; release → gone; Fake clock past expiry → absent; a stub `impl SharedState` overriding nothing yields `HOLDS_UNSUPPORTED`. Observed: `cargo test -p relais --lib shared_state` passes, including `holds_lists_live_seats_and_tickets` (both), `a_primary_lists_intents_and_drops_expired` (Fake), `the_default_holds_refuses_as_unsupported` and `in_tree_implementations_list_holds`.
- `programme holders --json` on a temp state dir with two claim files → both rows with holder, claimed-at, renewed, `node` = this node, `source` claim-file, `complete:false`, `partial.kind` local_only, exit 0; text mode warns on stderr. Observed: `programme_holders_json_lists_this_nodes_claim_files_as_partial` and `programme_holders_text_warns_on_stderr_and_keeps_stdout_data` pass.
- A seat in both sources → one row; differing holders → two rows and a conflict; `Refused("other")` → `partial` refused/other, not not_supported; a shared state slower than the wait → unreachable within the bound. Observed: the `holders` unit tests and `a_shared_state_that_does_not_answer_in_time_is_unreachable` pass.
- A failing shared-state selection (`shared_state = "external"` with no client in this build) under `--json` → one stdout object whose `exit` equals the status. Observed: `programme_holders_failure_under_json_is_one_object_whose_exit_is_the_status` passes. Closed pipe: `relais programme holders --json | true` → relais's own status (`pipestatus[1]`) 0; stdout closed (`>&-`) → 0. The output is smaller than the pipe buffer, so no write hits EPIPE here; that path is the shared `ctx::write_text`, which maps BrokenPipe to success. `--bogus` → exit 2.
- relais-fabric builds against the branch (default method). Observed: a copy of relais-fabric `main` with its relais git deps patched to this worktree (lock re-resolved), `cargo check --workspace --all-targets` → exit 0 (`relais v0.115.0` from the worktree; fabric keeps the default `holds()`).

## Full reviews (reference)

Round 1 and round 2: all six seats approve-with-changes; every round-1 finding was integrated by hand. Carried into implementation (round 2, medium or low, binding on the implementer):

- Merge: key (kind, resource); the `holds()` row wins and the claim file fills only `None` fields when holders match; differing holders show both rows and a stderr `conflict` warning. This overrides "one line per resource" above.
- `Hold::new`/`Holds::new` constructors (with `with_*` setters) because of `#[non_exhaustive]`; `kind` is a `HoldKind` enum, serde `snake_case`.
- Output via `writeln!` on locked stdout; `BrokenPipe` exits 0 quietly, text and `--json`.
- A `source` column (`primary` or `claim-file`); claim-file rows carry no expiry and may be stale (docs). The CLI passes the system clock as `now`, tests a fixed one. Times are unix seconds in `--json` (null when unknown), RFC3339 UTC in text, formatted with a crate already in Cargo.toml.
- JSON object also carries `"partial"` (null or `{"kind": not_supported|local_only|unreachable|refused|failed, "detail"}`, as built) and `"skipped"`; warning gets a `next:` line; control characters in fields are escaped; rows are not wrapped.
- Phase 2 can ship alone; before the fabric bump the view shows this node's claims only and says so.

<!-- panel: repos=relais adds=contract reviewers=backend,lang:rust,unix,tui,po,architect body-sha=52abcf3476c9 -->
