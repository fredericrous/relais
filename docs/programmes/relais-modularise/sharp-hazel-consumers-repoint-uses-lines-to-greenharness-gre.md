+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenbelay", "relais"]
+++
# Consumers repoint uses lines to greenharness greenlift

## Question

Other repositories still use `uses: fredericrous/relais/...` (the `rerun-unstarted` and `main-tests` actions, greenbelay's CI among them). They resolve only through GitHub's redirect, which holds while nothing is created at the old name. Repoint each reference to `greenharness/greenlift`, pinned to the same commit or a newer one.

## Answer looks like

- A search of the fleet's repositories finds no `fredericrous/relais` in a `uses:` line, and each repository's CI is green on the new path.

## Resolution

gist: 12 consumer repositories call greenharness/greenlift at the same refs; census 0 old, 19 new uses lines; all merged green

- 12 repositories called relais's shared CI by `fredericrous/relais`: greenbelay, greengate, greenrack, greencrag, greenspotter, greensummit, greentopo, grh, skills, beacon-sender (greenharness) and dotfiles, fleet-lsp (fredericrous). Each now names `greenharness/greenlift`: `rerun-unstarted.yaml@main` in all 12, `main-tests@1d7f0fc4` (same SHA) in the 7 that carry it. PRs, all merged on green: greenbelay #668 (the canary), greengate #897, greenrack #460, greencrag #11, greenspotter #123, greensummit #16, greentopo #94, grh #108, skills #191, beacon-sender #6, dotfiles #88, fleet-lsp #53.
- Census of the 44 non-archived, non-fork repositories of both owners (every YAML under `.github/`, `.forgejo/`, `.gitea/` on the default branch, read through the GitHub API): 0 `uses:` lines name `fredericrous/relais`, 19 name `greenharness/greenlift`.
- The redirect was already broken for the reusable workflow: greenbelay's and grh's `rerun-unstarted` runs on the old path ended `failure` with no job. After the merge, every repository whose rerun workflow follows CI ran it through `greenharness/greenlift/.github/workflows/rerun-unstarted.yaml@main` (`referenced_workflows`), ending `success` or `skipped`, never a startup failure. greencrag and greentopo trigger it on `Release` only: that line has not run yet; the target file exists on greenlift's main.
- `main-tests` resolved `greenharness/greenlift@1d7f0fc4` and posted `greensummit/main-tests` = success with the merge's push run as `target_url`: greenbelay 0531392 (run 52484628949), greenrack 214c029, greencrag 7c93e21 (52488010002), greenspotter 2cfb2ce (52488224072), greentopo 47497e4 (52488082939), grh 9e990c4 (52488304518), fleet-lsp 66b74f3 (52488379629).
- Merge order, and one deviation: the other 11 merged after greenbelay's canary run showed both lines working, its `Rerun unstarted jobs` run 52487697946 `success` through greenlift and its `main-tests` job `success`, but before its `greensummit/main-tests` status turned green. That status was first `failure` (`test-macos-15-intel: no report`), from an artifact-upload network error (ENOTFOUND) on the macOS-intel test leg, unrelated to the path. The rerun of that leg turned it green.
- Plan: [2026-12-29-consumers-uses-greenlift](../../plans/2026-12-29-consumers-uses-greenlift.md).
