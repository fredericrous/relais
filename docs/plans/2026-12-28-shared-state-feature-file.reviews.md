# Reviews: Shared state feature file

## plan-review-backend (sonnet), round 1 — 53k tokens, 75 s

Verdict: approve-with-changes

The plan is sound as markdown-only work, and `adds=` is not needed. I spot-checked the draft's Rules against `tick.rs`, parts of `node.rs` and `shared_state_cli.rs`, and saw no Rule that is flatly false.

Findings:
1. [medium] `tick.rs` behaviour after an abandoned hand-over has no Rule in its owning file. `withdraw` and `Abandon` live there, but the matching Rule sits in `work-programme-tickets`, and the draft's Notes do not point to it. A review of that code then lacks the Rule the Goal promises. Evidence: `tick.rs:318-342`, `tick.rs:440-462`, `features/work-programme-tickets.md:296`. Edit: add the Rule to the new file and name it in the plan.
2. [medium] The hand-over Outcome is false under `local`. It says the session holds the lease and the row names it, "or nothing is started", but `NodeDecides` allows a launch with neither. Evidence: `tick.rs:358-381`. Edit: qualify the Outcome "under a shared primary", and the renewal Outcome likewise.
3. [low] The Picture accounts for 11 files, while Verification expects 12 unmapped. The twelfth is presumably `tests/shared_state_cli.rs`, which the Picture omits and a directory listing would miss. Evidence: 11 non-`switch.rs` files under `src/shared_state/`, plus that test. Edit: draw it and name the paths checked.
4. [low] The Rule check omits the sources of the refusal and hook Rules. Evidence: `tests/shared_state_cli.rs:94-179`, `cli/ctx.rs:213`. Edit: add both to that row.

What I would measure: `greencrag for` over the 13 paths (11 sources, `switch.rs`, the test), giving 12 unmapped on base and 0 on the branch.

Patches:
```json
[
{"finding":1,"old_string":"hand-over; renewal and release;","new_string":"hand-over; an abandoned hand-over (it changes nothing more, and its withdrawal leaves no row naming the session and leaves another holder's ticket alone); renewal and release;"},
{"finding":2,"old_string":"what the conformance suite runs on. Its Notes say what `fake.rs` is for.","new_string":"what the conformance suite runs on. Its Notes say what `fake.rs` is for. The hand-over and renewal Outcomes are stated for a shared primary; under `local` the launch proceeds with no lease or row."},
{"finding":3,"old_string":" 9 other files there   -> no feature      -> share-state-between-nodes\n","new_string":" 9 other files there   -> no feature      -> share-state-between-nodes\n tests/shared_state_cli.rs -> no feature  -> share-state-between-nodes\n"},
{"finding":3,"old_string":"| `greencrag for` over every tracked `shared_state` path, base |","new_string":"| `greencrag for` over every tracked file in `src/shared_state/` and `tests/shared_state_cli.rs`, base |"},
{"finding":4,"old_string":"`conformance.rs` and `docs/shared-state.md` |","new_string":"`conformance.rs`, `tests/shared_state_cli.rs`, `cli/ctx.rs` and `docs/shared-state.md` |"}
]
```

## plan-review-backend (sonnet), round 2 — 58k tokens, 13 s

Verdict: approve-with-changes

Round-1 findings:
1. resolved. The abandoned hand-over Rule is in the draft (line 58) and named in the plan's Features section. Its wording has one new problem, below.
2. resolved. Both Outcomes are now qualified "Under a shared primary", and the plan says so.
3. resolved. The Picture draws the CLI test, and Verification names the paths behind the 12 unmapped files.
4. resolved. The Rule check now reads `tests/shared_state_cli.rs` and `cli/ctx.rs`.

New finding, not a blocker:

5. [low] The new Rule says an abandoned hand-over "makes no further change to the row" (the plan says "changes nothing more"). The code still gives the session's lease back after noticing the abandonment, which changes the row's hold. The "each Rule holds" check would fail on this, and a later review could flag correct code. Evidence: `crates/greenlift/src/shared_state/tick.rs:395-397`. Edit: in the plan, apply the patch. In `features/share-state-between-nodes.md` line 58, replace "makes no further change to the row" with "writes nothing more on the row, though it may still give its own hold back".

The other edits hold together.

What I would measure: `greencrag for` over the 13 paths, giving 12 unmapped on base and 0 on the branch.

Patches:
```json
[{"finding":5,"old_string":"(it changes nothing more, and its withdrawal","new_string":"(it writes nothing more on the row, though it may still give its own hold back, and its withdrawal"}]
```

## codex, final review

Verdict: approve-with-changes

Findings:
1. [high] Cleanup is described as guaranteed release, although release can fail. The hand-over Rule promises the lease “back”; the local-write Rule similarly promises completion rather than one attempt. Evidence: features/share-state-between-nodes.md:57,61; crates/greenlift/src/shared_state/tick.rs:399; crates/greenlift/src/shared_state/node.rs:188,377. Edit: require both Rules to describe one release attempt, preserving the original failure and reporting unsuccessful cleanup.
2. [medium] Renewal lacks two caller-visible branches: another node’s recorded session can cause `Lost` without a competing live hold, and a failed row write retains the acquired or renewed hold. The blanket claim of an unheld row obscures the first exception. Evidence: crates/greenlift/src/shared_state/tick.rs:625,645,650,655,673. Edit: explicitly cover record-based refusal, attempted give-back of a newly acquired hold, and retention after a failed renewal write.
3. [medium] Verification checks truth but not ADR-0099’s required atomicity. Several bullets combine independently observable outcomes—for example, peer eligibility with seat consumption, and compensation with preservation of the local answer. Evidence: features/share-state-between-nodes.md:54,61; plan:74; supplied harness.feature-map contract. Edit: split these Rules and require one caller-visible outcome per bullet.

What I would measure: zero unsupported guarantees across cleanup-failure and renewal-conflict paths; zero Rules containing independently observable outcomes; exactly one owner per targeted file, with no new mapping diagnostics.

Patches:
```json
[
  {
    "finding": 1,
    "old_string": "the give-back after a refused local write;",
    "new_string": "best-effort give-back after a failed hand-over row write or a refused local write. Rewrite both give-back Rules to promise one release attempt, not successful release. State separately that a release failure is reported without replacing the original failure;"
  },
  {
    "finding": 2,
    "old_string": "renewal and release;",
    "new_string": "renewal and release. Add separate renewal Rules: another node's different recorded session causes Lost even without a competing live hold; a hold newly acquired on that refusal path receives a give-back attempt; a failed renewal row write retains the hold for repair on a later pass;"
  },
  {
    "finding": 3,
    "old_string": "## Verification\n\n| Check | Expected | Observed |",
    "new_string": "## Verification\n\nSplit Rules that combine independently observable outcomes, including peer eligibility versus seat consumption and compensation versus preservation of the local answer. Check every Rule against ADR-0099's requirement of one caller-visible outcome per bullet.\n\n| Check | Expected | Observed |"
  }
]
```

All three are applied in the feature file's Rules, with no edit of the plan body.
