# Full reviews: Ctrl-C during a launch's catch-up

Panel seats ran on sonnet; Codex on gpt-6-astra.

## Round 1 (body b920d6b695aa)

The first design left a git step running on the second signal.

- backend, approve-with-changes (64k, 108 s): a release gives up a busy claim
  lock once a signal is pending; a left step loses its pipes; a signal racing
  `stop_deferring`; the picture overclaims; no check of a second signal during
  a read.
- lang:rust, approve-with-changes (57k, 111 s): SIGPIPE in a left step; three
  untested claims; coalescing signals; the restore race; a panicking thread.
- tui, approve-with-changes (32k, 34 s): `eprintln!` panics on a closed
  stderr; no hint while greenbelay is asked; the left step is not named.
- unix, approve-with-changes (50k, 69 s): the lock wait; the closed stderr; a
  left step's pipes; the hand-over's exit code.

Applied: no step is left any more, the second signal waits for it, which makes
the left-step findings moot; the others are in the body.

## Round 2 (body 6c747a23d365)

- backend (61k, 75 s), tui (36k, 31 s), unix (48k, 68 s), all
  approve-with-changes: the stderr protection must reach the launch's exit,
  the release's warnings included. Carried.
- lang:rust, approve-with-changes (60k, 171 s): the closed-stderr test must
  write under the held claim; the hand-over's failure keeps its exit code.
  Carried.
- tui: the hint must say the release is still to come. Carried.

## Codex

approve-with-changes. High: re-deferring leaves an instant with the default
handlers before the clean-up; fixed in the body (the deferral lasts until the
session is started). Medium: check the signal between the git commands of a
set-aside. Carried.

## Backend, final body (88ac2cae1ef7)

approve-with-changes (36k, 49 s): blocker resolved. Carried: read `pending()`
after the restore; end the hint's watcher at the last read before the start; a
unit test of the decision after the start.
