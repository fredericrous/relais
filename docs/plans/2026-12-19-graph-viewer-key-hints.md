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

`cargo test -p relais --bins programme::graph` passes. Observed per test:
- `a_key_that_cannot_act_shows_a_notice_for_two_seconds`: `Right` with
  `last_left() == 0` sets "all columns fit"; still shown at 2 s, gone at 3 s
  with `tick` true; `Home` on a scrollable window leaves none.
- `f_with_no_worked_ticket_shows_a_notice`: `f` with no worked ticket sets
  "no worked ticket to follow"; `f` with one clears it.
- `the_notice_takes_the_screens_last_row_and_no_other`: on a 12-row screen
  the notice is row 11 and the key list's 8 rows are unchanged.
- `a_notice_shows_on_the_failure_screen_too` (tty.rs, through `compose`): the
  notice is the last row when nothing loaded.

`compose` wraps the screen drawn, so the failure screens carry the notice too.
