+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# stranded dry-run fetch needs git that accepts --no-auto-maintenance

## Question

`programme stranded --dry-run` now fetches the board with `--no-prune --no-auto-maintenance`. A git older than the flag (a reviewer recalls it arriving around git 2.30) would refuse it, so every dry-run fetch on that host would fail. hidden-bean ran it with git 2.56.1 only. Is the oldest git on every host that runs `stranded --dry-run` new enough, and if not, should the fetch drop the flag or fall back? Low priority. Source: leftover of hidden-bean (greenlift PR #1932).

## Look at
- greenlift `crates/greenlift/src/cli/programme/stranded/repository.rs`: the dry-run fetch arguments.
- git's release notes for the version that added `fetch --no-auto-maintenance`.
- `git --version` on each host of the fleet that runs the drive.

## Answer looks like
The git version that added the flag, with a source, and the oldest git version on the fleet's hosts. Either every host is new enough, stated with the versions found, or the dry-run fetch handles an older git, with a test.
