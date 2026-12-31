+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["fluent-ferry-install-relais-v0-129-0-on-this-mac-the-build-th"]
repos = ["relais"]
+++
# cut a relais release that holds murky-hearth's fix and install it

## Question

Filed from the leftovers of [level-fork](level-fork-a-peer-starts-a-never-ran-row-named-for-another.md)
(greenlift PR #1821, merged as c99c44c259). It showed on the deployed primary
that a peer starts a never-ran row naming another node, but only with a client
built from main: the Mac's installed relais (0.125.0+fabric.1) and the newest
tag v0.129.0 do not hold murky-hearth's fix (greenlift PR #1743, merged as
e8e50fc9a3, `tick::start_never_ran`; the session named c1c317f371, which no
tag holds either). The open fluent-ferry installs v0.129.0 only, so it does not
cover this.

Cut the next relais release from main with the `tag-release` skill, so it holds
e8e50fc9a3 (and dapper-pillar's 9e4a346f81, which silver-teapot waits for), and
install it on this Mac by the same path fluent-ferry uses (after its `migrate`).

## Look at

- `git tag --contains e8e50fc9a3` and `git tag --contains 9e4a346f81` on origin.
- `greenbelay board --repo relais` first: another session may be releasing.
- fluent-ferry's Resolution and Handoff: the install needs `migrate`, which
  refuses while the orchestrator runs or a session holds a claim.

## Answer looks like

A published tag that contains e8e50fc9a3 and 9e4a346f81, and `relais --version`
on this Mac reporting it. If the install cannot run from a ticket session for
fluent-ferry's reason, cut the release, say so and hold the install.
