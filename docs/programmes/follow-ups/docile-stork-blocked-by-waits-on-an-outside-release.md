+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
due = "2026-12-25"
+++
# blocked_by waits on an outside release

## Question

A ticket can wait only on another ticket of its own map: `blocked_by`
counts a blocker cleared when that ticket is `closed`
(`crates/greenlift-programme/src/programme/analysis.rs`, the `Blocked`
standing), and `relais programme check` refuses any entry that is not a
ticket here ("blocked_by names `…`, which is not a ticket here"). A ticket
that waits on something outside the repository, an upstream release above
all, has no way to say so: it reads ready, and every driver or session
that picks it up spends a turn finding the release still missing.

The case that raised it (2026-12-25): homelab
`docs/programmes/follow-ups/fair-donkey-drop-authelia-max-age-zero-patch-on-v4-39-29.md`
waits for Authelia v4.39.29 (latest on 2026-12-25: v4.39.28). A session
was sent to it, checked `gh api repos/authelia/authelia/releases`, and
stopped with nothing done. It will keep doing so until the release ships.

Add an outside wait a ticket can declare, for example
`waits_on = ["github-release:authelia/authelia>=v4.39.29"]`, under which
the ticket stands `Blocked` (or a new `Waiting` standing that names the
condition) until the condition holds, and then becomes ready with no
person touching it.

Decide:

- The field's shape: a new `waits_on` list beside `blocked_by`, or a
  prefixed entry in `blocked_by` itself. `check` validates the syntax
  either way.
- The condition kinds for a first cut: a GitHub release (or tag) at or
  above a version is the one needed now; say whether a merged PR or a
  closed issue come along or wait.
- Where the network read lives. Standings are computed from local files
  today (`analysis.rs` is pure); a forge call there would put the network
  in every `frontier`, `drive` pass and hook. Likely: a cached answer
  (state dir, a TTL of hours) refreshed by the drive tick or by a
  separate `relais programme waits refresh`, with standings reading only
  the cache.
- What an unreachable forge or an unknown answer means: the ticket stays
  waiting (never ready on a failed read), and `drive` says why.
- Version comparison: semver on the tag with a leading `v` stripped;
  what a tag that does not parse does.
- How it renders: `frontier`, `drive` and the relais pane show the
  condition, and when it was last checked.

## Look at

- `crates/greenlift-programme/src/programme/analysis.rs` (standings,
  `check`), `model.rs` (`Ticket`), `parse.rs` (frontmatter).
- `start_order.rs`: how a ready ticket is ranked once the wait clears.
- `due` (`model.rs`, `Ticket::due`): the existing "not ready until" rule,
  date-based, to sit beside.
- homelab fair-donkey (above), the first ticket to carry the field.

## Answer looks like

A merged relais PR in which a ticket with `waits_on` on an unreleased
GitHub version stands waiting in `frontier` and `drive`, with the
condition shown, and becomes ready once the release exists, from a cached
read with no network call in the standing computation itself. `check`
refuses a malformed condition. Tests cover released, unreleased, and
unreachable-forge answers. A follow-up (or the same PR, if it is in
reach) adds `waits_on` to homelab fair-donkey.
