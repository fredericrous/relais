+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
due = "2026-12-16"
+++
# Measure changelog fragments on the first relais release

## Question

t18 shipped `amont changelog new|collect|check` (amont 6.3.1) and a `warn` pre-push `changelog` check in `greengate.conf`. Did the first relais drive and release after it go as planned, and is `check` ready to block?

## Look at

- `docs/programmes/drive-only/t18-changelog-fragments.md` (Resolution), amont `docs/plans/2026-12-01-changelog-fragments-per-pr.md` (Outcome).
- `amont --version` on every host that pushes to relais.
- The release PR and the release workflow's `## vX` check.

## Answer looks like

Conflicts on `CHANGELOG.md` or `changes/` over the drive (target 0), and whether a `collect` release passed the workflow. If both hold and every pushing host has amont 6.3.1, raise the `changelog` check in `greengate.conf` from `warn` to `block`. If a fragment PR conflicted or `collect` failed the check, revert the check and the `tag-release` step 0b.
