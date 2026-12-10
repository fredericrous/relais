---
status: done
branch: prog/follow-ups/f77-merged-prog-branch-not-in-flight
repos: [relais]
adrs: []
ticket: relais:follow-ups/f77-merged-prog-branch-not-in-flight
plan-id: p-01M9GC3F77MERGEDPROGBRANCH
---
# A merged prog branch holds no ticket

## Goal

`branch_tips` (`crates/relais/src/programme/load.rs`) skips a `prog/<slug>/<id>` ref whose own commits are already in origin's default branch, so the open ticket reads ready, not in flight.

## Design

A ref is merged when it has commits `base..ref` and `git merge-tree --write-tree base ref` yields base's own tree: merging it changes nothing, a squash or rebase merge (another sha); a merge-commit or fast-forward merge leaves the tip on base and still reads as a fresh claim. A ref with no commit of its own is a fresh claim and stays in flight. Offline; no `gh`. No default ref, an old git or a conflict reads as not merged.

## Verification

`a_prog_branch_whose_work_is_on_the_default_branch_holds_no_ticket` in `tests/it/programme_cli.rs`: fresh branch in flight, unmerged work in flight, same change landed on main under another sha is ready.

Observed: the test passed; the three frontier outputs were `["B"]`, `["B"]`, `["B","D"]`. Only a squash or rebase merge is detected.

## Code review

Declared code review for relais: none — one read-only git helper and its test.

## Decision log

- No review panel: a ticket agent's small change; the push hook's implementation review still runs.

## Implementation review

- approve-with-changes: comment and gist overstated (fixed, `holds-until:` added), observed result recorded, read-only doc loosened; candidates fine.
- Delta: approve-with-changes; plan Design wording fixed; the `holds-until:` line inside the doc block is `deliberate: rustdoc skips it and a further review round would be owed for a comment move`.
