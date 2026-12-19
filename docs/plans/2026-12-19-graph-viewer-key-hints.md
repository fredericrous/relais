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
2. `compose` draws the notice on the last row.

## Verification

Unit tests in `graph/view.rs`: one per case, plus the 2 s expiry.
