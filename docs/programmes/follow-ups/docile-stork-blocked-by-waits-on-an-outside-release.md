+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: a ticket declares `waits_on = ["github-release:<owner>/<repo>>=<version>"]`, stands `Waiting` until a cached forge read finds the release, and needs no person to become ready.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/docile-stork-blocked-by-waits-on-an-outside-release.md

- Shape: `waits_on` is a separate list beside `blocked_by`, which still names tickets only.
  It is allowed on any ticket type.
  A malformed entry is a `check` problem on its line, and the ticket also stays waiting (`Invalid`), so it never reads ready.
- Kinds: only `github-release` for now. A merged PR or a closed issue waits until a ticket needs one.
- Network: one cache file per condition under `<state>/programme/waits/`, named by SHA-256, written under a per-condition lock.
  A `met` answer is never replaced.
  Two things refresh it: `greenlift programme waits refresh [<dir> | --all]`, and the drive pass before `eligible()`, for stale entries only.
  The TTL is 1 h, or 10 min for an unknown answer. A dry run neither calls `gh` nor writes the cache.
  Standings only read the cache, which is passed to `Programme::standings` explicitly.
- Failed read: the condition reads `unknown (<reason>)` and the ticket keeps waiting. `waits refresh` then exits 1.
- Versions: a leading `v` is stripped, and 1 to 3 numeric parts are compared padded with zeros.
  Drafts, prereleases and tags that do not parse are ignored.
  Releases are paged until one matches or the list runs out. An incomplete read is `unknown`, never `unmet`.
- Rendering: `frontier` prints `<id> waits on <condition>: …` on stderr, followed by the refresh hint.
  `show` (text and JSON) and the pane list `waiting`. The plugin's decoder learned `waiting` and `held`.
  A drive pass prints the lines and `; N waiting on an outside release`.
  It holds back budget retries and released branches whose wait is unmet, and starts no drained run while every open ticket waits.
  A ticket only waiting tickets block is said to sit behind one.
  `relaunch` and a hand `launch` refuse a ticket whose wait is unmet: exit 8, claim given back, `next:` names the refresh.
  `waits refresh --json` prints the answers as one array.
- Live check (2026-12-26, built binary, real GitHub):
  - `authelia/authelia>=v4.39.28` read `met`, and its ticket became ready.
  - `>=v999.0.0` read `unmet, latest v4.39.28`, with every page read in 4.7 s.
  - A failing `gh` gave `unknown (error connecting to api.github.com)`, and both tickets stayed waiting.
- Plan: docs/plans/2026-12-26-waits-on-outside-release.md.
