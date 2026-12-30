+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# greenlift make check lint-tools pins greenspotter 0.24.0 but 0.25.0 is installed

## Question

Found by primal-kelp (greenlift PR #1721, 2026-12-30). `make check` fails at `lint-tools` on the Mac because greenspotter 0.25.0 is installed and the Makefile pins 0.24.0; the session ran it with a temporary 0.24.0 download. Bump the Makefile pin to the installed release (checking 0.25.0 passes on the tree), or make `lint-tools` accept a newer patch/minor.

## Look at

- Makefile (lint-tools target and its greenspotter pin)

## Answer looks like

`make check` passes on this Mac with the installed greenspotter and no temporary download.
