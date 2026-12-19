---
status: done
branch: prog/follow-ups/f217-graph-viewer-key-hints
repos: [relais]
ticket: relais:follow-ups/f217-graph-viewer-key-hints
---
# The graph viewer says why a key did nothing

## Goal

In `relais programme graph`, a key that cannot act (a scroll key when every
column fits, `f` with no worked ticket) shows a footer notice for 2 seconds
instead of staying silent.

## Steps

1. `View` keeps a notice with an expiry; `press` takes whether a ticket is
   worked, sets "all columns fit" or "no worked ticket to follow", and clears
   the notice on every key; `tick` ends it after 2 s and asks for a redraw.
2. `compose` draws the notice on the screen's last row (rows padded to the
   height first, so no line of a short frame is replaced).

## Verification

`cargo test -p relais --lib programme::graph`: passes, with
`a_key_that_cannot_act_shows_a_notice_for_two_seconds`,
`f_with_no_worked_ticket_shows_a_notice` and
`the_notice_takes_the_screens_last_row_and_no_other` among them.
