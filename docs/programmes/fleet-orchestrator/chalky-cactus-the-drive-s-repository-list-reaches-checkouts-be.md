+++
type = "task"
mode = "afk"
status = "open"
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
