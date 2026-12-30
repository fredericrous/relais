+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenlift"]
+++
# the drive's repository list reaches checkouts behind eight hung ones

## Question

Since lush-toad (greenlift PR #1695), `Repos::refresh` reads each checkout's origin
through the pass's gate, eight at a time, under the shared 30 s wall. When eight or more
hung checkouts sort first, they use up the wall, and the checkouts after them are never
read by the listing: a known one keeps its old entry, but a new one there is never
listed, on any pass. Should the listing read checkouts not yet listed first, or stop
counting a hung read against the others, so every checkout is reached?

## Look at

- `crates/greenlift/src/cli/programme/drive.rs`: `Cloner::sync` and `Repos::refresh`.
- `crates/greenlift-programme/src/programme/load/origins.rs`: the gate, its wall and
  `origin_url`.
- `docs/plans/2026-12-30-drive-repository-list-shares-origin-wall.md`, and the test
  `a_drive_asks_each_hung_plain_checkout_once`.

## Answer looks like

A merged change with a test: eight or more hung plain checkouts sorting first, plus a
healthy unlisted checkout after them, and one drive pass lists the healthy one.

## Resolution

gist: origin reads get their own higher permit ceiling, so hung checkouts no longer hold other reads of the list back.

The listing was not reordered: an unlisted hung checkout looks like an unlisted healthy
one. Origin reads are counted against a ceiling of 64 (less where the open-file limit
allows fewer, the gate's limit where that is higher) from the same permit pool, and the
drive lists that many checkouts at once. Ordinary git is unchanged.

The limit that remains: as many hung checkouts as the origin ceiling still spend the
30 s wall, and the checkouts after them are not listed on that pass.
