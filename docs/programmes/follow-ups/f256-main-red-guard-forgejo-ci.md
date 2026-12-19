+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The main-red guard reads Forgejo CI too

## Question

Filed from the main-red guard plan (`docs/plans/2026-12-18-main-red-guard.md`,
Non-goals). The guard reads main's CI only from GitHub, through `gh`. A
repository on `git.daddyshome.fr` reads as `unknown`, and the guard fails
open there with one `main CI not read` line. Should the guard read Forgejo
Actions runs and jobs too, so that a red main on a Forgejo-hosted repository
also holds launches?

## Look at

- `crates/greenlift-programme/src/programme/main_ci.rs`: the `CiSource`
  trait, and `judge`, which works per job.
- `crates/relais/src/cli/programme/ci_gh.rs`: the GitHub source, and
  `repo_ref_for`, which refuses a non-GitHub remote.
- The Forgejo Actions API for runs and jobs (mTLS and token, as the
  `forgejo-recipes` skill describes), and whether its jobs carry per-step
  status the way GitHub's do.

## Answer looks like

Either a `ForgejoCiSource` implementing `CiSource`, chosen from the origin
host, with a test on recorded Forgejo JSON. Or a Resolution that says why
Forgejo repositories keep failing open: no per-job data, or no programme
there that needs it.
