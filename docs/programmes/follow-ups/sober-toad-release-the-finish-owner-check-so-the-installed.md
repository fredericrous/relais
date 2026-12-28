+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Release the finish owner check so the installed relais runs it

## Question

PR #1579 (merge `809674beb6`) makes a `finish` run ask the branch's owner again
before it starts. It is merged but not released. The installed `relais` 0.125.0
still starts `finish` runs without the check until the next release. Cut the
release with the `tag-release` skill, install it, and confirm the installed
binary carries the check.

Filed from the answer of ticket quirky-kitten, as its leftover.

## Look at

- `docs/programmes/follow-ups/quirky-kitten-a-finish-run-asks-for-the-owner-again-before-it.md`: the Resolution.
- `docs/plans/2026-12-28-finish-run-asks-owner.md`: the plan that was reviewed.
- Check `greenbelay board --repo relais` first: a branch `chore/release-v0.128.0` is at `809674beb6`, so someone may already be releasing.

## Answer looks like

A tagged release that contains `809674beb6`, installed on this host, with the
owner check present in the installed binary.

## Done when

- The release is published and the tag is pushed after the commit's HEAD is confirmed.
- The installed `relais` reports the new version, and a `finish` run on a held branch waits when its owner is live.
