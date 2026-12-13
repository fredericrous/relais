+++
type = "research"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais", "greengate"]
+++
# Release-note conflicts serialise a drive

## Question

In the agents-many-nodes drive every merge made the next PR conflict in `CHANGELOG.md` and `docs/shared-state.md`, so the driver held a ready ticket for 16 hours and wrote "at most two agents on relais" into the Handoff (t15). What lets sibling tickets in one repository merge without that conflict: changelog fragments per PR, entries collected at release, or the driver merging main into branches already in flight? Does the fix belong in relais, in amont's land, or in the skill?

## Look at

- t15's Resolution.
- The relais and homelab PRs of the agents-many-nodes drive (#594, homelab #1294 to #1304): which files conflicted on each rebase.
- How `tag-release` and `amont land` treat `CHANGELOG.md` today, and the worktree-task F1 rule for a conflict that only keeps both sides of the release notes.

## Answer looks like

The count of conflicts per file in that drive, the option chosen with why, and the task ticket that builds it.

## Resolution

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/drive-only/t16-changelog-conflicts-serialise-a-drive.md

Method: every rebase and every merge of main into a branch of an-t17 to an-t31, in relais and homelab, was reproduced with `git merge-tree --write-tree --name-only` from the branch reflogs (a rebase reproduced as one three-way merge over its range: inferred to be equivalent).

**relais, whole drive (11-24 03:28 to 11-26 08:25):** main was brought into a sibling branch 37 times, and 26 of those conflicted.

| File | Conflicted events |
|---|---|
| `CHANGELOG.md` | 24 (20 of them the only file; 11 of the 14 PRs hit it) |
| `docs/shared-state.md` | 3 (an-t17, an-t18: bullets appended to the same list) |
| `.adr/packs/decisions.pack` (generated) | 3 |
| `crates/relais/src/cli/programme.rs` | 1 |
| `crates/relais/tests/shared_state_cli.rs` | 1 |

The ticket said "every merge": that holds for `CHANGELOG.md` only. Of the 16 changelog conflicts traced to their cause, 13 came from one sibling PR writing its paragraph right after `## Unreleased` and 3 from a release inserting `## vX` at the same spot. Clean merges were also wrong, silently: the an-t24 merge `46f4ca30c` deleted 23 lines by hand after the three-way merge copied the v0.87.0 paragraphs back under Unreleased. Homelab had 9 conflicts in 19 events, all in the map's Decisions so far list.

Today `tag-release` does not mention `CHANGELOG.md`, `amont land` has no logic for it, worktree-task F1 keeps both sides of the conflict instead of preventing it, and greenbelay carries the review across (`reviewed-by-patch-notes-moved`). Neither relais nor amont has fragments or a union merge. The `## Unreleased` pattern is fleet-wide (amont, greenbelay, greenspotter, grh, fleet-lsp, greensummit).

**Chosen: a release-note fragment per PR**, a new file under `changes/`, which a release collects. A new file never conflicts with a sibling or a release, a fragment never moves on a rebase so `reviewed-by-patch` holds, and since nothing requires a branch to be up to date before merge (inferred: no branch protection, no behind-main rule in land or merge-when-green), siblings merge in any order without a second rebase. Rejected: notes collected from PR bodies (the text would leave the reviewed tree), the driver merging main into branches in flight (moves the conflicts to the driver, puts it inside independent sessions, misses the silent defects), `merge=union` (inferred: GitHub ignores merge drivers; interleaves prose), appending at the end of Unreleased (same conflict).

The fix spans amont (a collector subcommand, not `land`), the skills repo (`tag-release`, worktree-task) and relais (first adopter): [t18](t18-changelog-fragments.md). The map Decisions lines conflict for the same reason: [t19](t19-map-decisions-lines-conflict.md).
