+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# the old node says report refused and lease lost once

## Question

From rural-nectar (greenlift PR #1685), filed by its fold.
The old node repeats its `report of <session> refused` and `lease lost` lines on
every pass after a takeover. Each should be said once, as nutty-fawn did for
`say-refused`.

## Look at

- rural-nectar's evidence `~/.claude/greenbelay/attestations/rural-nectar/`.
- [nutty-fawn](nutty-fawn-say-refused-says-its-line-once-across-drive-pass.md).

## Answer looks like

Across two passes of the old node each line appears once, with a test that fails
without the change.

## Resolution

gist: a drive run by hand now says each `lease lost` notice and refused report once, keeping its own record, so it still says once what only the tick printed.

- The tick already said each once (nutty-fawn and the `lease-lost-<id>` mark).
  rural-nectar's repeats came from `programme drive` run by hand, which repeated
  both by design.
- A hand drive now reads and writes `<marker>.hand` and also writes the tick's
  marker, so the tick does not repeat it. A renewed lease drops both.
  decided-by: agent (ADR-0080); it reverses nutty-fawn's rule for a hand drive.
- A session already fenced is still not said again by either.
- Verified: with the old `fleet.rs`, five of the new or extended
  `drive::fleet` tests fail; with the change the `programme::drive` tests pass.
- Plan: `docs/plans/2026-12-30-old-node-says-each-line-once.md`.
