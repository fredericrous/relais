+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A release tag off main's first-parent line fails in seconds

## Question

On 2026-12-23 relais v0.117.0 was tagged on the release PR's branch commit
(01a8b3b92), not on the PR's merge commit on main. The Release workflow's
first job, "the tag says what the manifest says" (`guard` in
`.github/workflows/release.yaml`), passed: the version and the CHANGELOG
section both matched. The build then ran, and `scripts/ci-release-platforms.sh`
looked for push-to-main runs whose `head_sha` is the tagged commit. There were
none, because main's CI runs on the merge commit, so the script waited 2400 s,
failed with "let main's CI finish on this commit", and published nothing (run
51211130499). The tag cannot be moved, so v0.117.1 was cut. v0.116.0 was
tagged on its merge commit (cfcab341a) and passed.

A tag off main's first-parent line can never pass that gate, so it should fail
in the first job, in seconds, and name the commit to tag.

Can the `guard` job also refuse a tag whose commit is not on `origin/main`'s
first-parent history, and name the merge commit that should have been tagged?

## Steps

1. In `guard`, for a tag push only (`github.ref_type == tag`), check out with
   `fetch-depth: 0` (or fetch `origin/main`), then check that the tagged commit
   (`$GITHUB_SHA`) is on `git rev-list --first-parent origin/main`.
2. When it is not, find the merge on main whose second parent is the tagged
   commit (`git rev-list --first-parent --merges origin/main`, then
   `git rev-parse <merge>^2`). Print `::error::` naming that merge commit and
   say to tag it, then exit 1. When no such merge exists, say the commit is not
   on main's first-parent line and exit 1 anyway.
3. Put the check in a script beside `scripts/ci-release-platforms.sh`, so it can
   be tested without a runner, and call it from `guard`.
4. Test (find the existing script tests and add to them): a tag on a branch
   commit that a merge on main brought in fails in the first job, with that
   commit's sha and the merge's sha in the message; a tag on the merge commit
   passes.
5. Leave the `ci-release-platforms.sh` wait as it is. It is still the right
   check for a commit that is on main.

## Look at

- `.github/workflows/release.yaml`: the `guard` job and the job that calls
  `scripts/ci-release-platforms.sh`.
- `scripts/ci-release-platforms.sh`: the push-to-main `head_sha` lookup and
  its `JOBS_JSON` test seam.
- Run 51211130499 (the failed v0.117.0 release) and the v0.116.0 run on
  `cfcab341a`, which passed.

## Answer looks like

A merged change in which a tag on a branch commit fails the `guard` job
within seconds, naming the sha of the merge that should have been tagged, and
a tag on the merge commit passes `guard`. The test is in the repository's
existing script tests and runs in CI.
