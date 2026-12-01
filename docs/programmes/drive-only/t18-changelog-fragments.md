+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t16-changelog-conflicts-serialise-a-drive"]
repos = ["amont", "skills", "relais"]
+++
# A PR writes a release-note fragment, a release collects them

## Question

How does a PR record its release note without editing `CHANGELOG.md`, and how does a release collect the notes (t16)? Build `amont changelog new|collect <version>|check`: fragments live in `changes/` at the repository root; `collect` writes them under a new `## v<version>` heading after `## Unreleased`, in order of each fragment's first commit on main, and deletes them in the release commit; `check` refuses a direct edit under `## Unreleased`. Keep `changes/` out of the test gates' inputs, so a notes-only change does not rerun `cargo-test`. `tag-release` runs `collect` before the tag; worktree-task F1/F8 and the plan template name the fragment. relais moves its Unreleased content into fragments.

## Look at

- t16's Resolution.
- amont's CLI and its greensummit inputs; relais `.github/workflows/release.yaml` (`## vX` check).
- `skills` repo: `parts/gate/skills/tag-release`, `parts/workflow/skills/worktree-task`.

## Answer looks like

Two sibling relais PRs each add a fragment and merge in either order with no rebase between them. The release PR built by `amont changelog collect` puts both entries under `## vX` in merge order, with `changes/` empty, and the release workflow passes.
