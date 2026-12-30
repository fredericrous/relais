+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["fluent-ferry-install-relais-v0-129-0-on-this-mac-the-build-th"]
repos = ["relais"]
+++
# a signalled live tick stops between root resumes, on a build with the fix

## Question

Filed from the leftovers of [dapper-pillar](dapper-pillar-a-signalled-live-tick-stops-between-root-resumes.md)'s session (greenlift PR #1663, merged). It could not check the fix live: the installed relais was 0.125.0+fabric.1, and no release tag contains the fix (9e4a346f81, merged in PR #1621); the newest tag, v0.129.0, was cut before it. No launchd tick job was loaded either.

Once a release that contains 9e4a346f81 is cut and installed on this Mac (the install path and its `migrate` are fluent-ferry's), and the watcher job is loaded (`relais install --watcher --write`), signal a running `programme tick` during its root resumes and read its closing line in the job's log.

## Look at

- `git tag --contains 9e4a346f81` on origin, and `relais --version` on this Mac.
- The launchd job and its log; [old-gopher](old-gopher-find-what-drives-the-relais-tick-on-this-mac-wit.md) says what drives the tick now.

## Answer looks like

The log line "the next tick takes what the watch did not start" from a live tick that a signal stopped between root resumes, with the build version it ran on. If no release carries the fix yet, say so and stop.
