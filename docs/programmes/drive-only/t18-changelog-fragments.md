+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t16-changelog-conflicts-serialise-a-drive"]
repos = ["greengate", "skills", "relais"]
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

## Resolution

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/drive-only/t18-changelog-fragments.md

Built across three repositories, plan in amont `docs/plans/2026-12-01-changelog-fragments-per-pr.md` (pointer plans in skills and relais):

- **amont:** `amont changelog new|collect <version>|check` (#590; 14 unit and 14 integration tests, including both merge orders). `changes/<slug>.md` is the fragment; `collect` writes `## v<version>` after `## Unreleased` in first-parent order and deletes the fragments; `check` exits 1 on a direct edit under `## Unreleased` or an empty fragment.
- **A release gap, found and fixed:** v6.3.0 was tagged but never published, because its release guard compares three files with the tag (`Cargo.toml`, `greenharness.toml` `[extension] version`, a `## v<version>` heading in `CHANGELOG.md`) and the bump had touched `Cargo.toml` only. The tag stays; v6.3.1 carries the content. `tag-release` now says to bump every file the guard reads and lists them.
- **skills:** `tag-release` step 0b runs `collect`; worktree-task F1/F8 and the plan template name the fragment.
- **relais:** the first fragment, `changes/changelog-fragments.md`, and a `warn` pre-push `changelog` check in `greengate.conf`. Raise it to `block` once amont 6.3.1 is installed on every host that pushes to relais; an older amont fails on the unknown verb.

Not yet observed: two sibling relais PRs merging in either order, and a relais release built by `collect` passing the release workflow's `## vX` check. [f64](../follow-ups/f64-changelog-fragments-first-release.md), due 2026-12-16, measures it on the first relais release after this one (target: 0 conflicts on `CHANGELOG.md` or `changes/`); roll the check and the `tag-release` step back if one recurs.

Observed by reading: `cargo-test` in `greengate.conf` is scoped to `*.rs,*.toml,Cargo.lock,*.ts,*.json,claude-plugin/**/*.md,crates/**/*.md`, which no `changes/*.md` matches, so a notes-only change does not rerun it.
