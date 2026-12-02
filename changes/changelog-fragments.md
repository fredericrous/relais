Release notes now live in one file per pull request, so sibling PRs and a
release no longer conflict in `CHANGELOG.md` (drive-only t16: 24 of 26
conflicts in one drive). A change writes `changes/<slug>.md` with `amont
changelog new` (amont 6.3.1) instead of editing `## Unreleased`; the release
commit runs `amont changelog collect <version>`, which folds the fragments
under `## v<version>` in merge order and deletes them. A `warn` pre-push check
in `greengate.conf` (`amont changelog check`) flags a direct edit under
`## Unreleased`; it becomes `block` once every host that pushes here has amont
6.3.1.
