# Full reviews: root resume stops on signal

## Round 1 (body becc16f1d9e3)

- **backend** (sonnet) — approve-with-changes, 66k tokens, 72 s.
  1. [medium] "The next tick takes both" has no Verification entry. Accepted.
- **lang:rust** (sonnet) — approve-with-changes, 58k tokens, 60 s.
  1. [low] Assert no relay entry in the root store after the signal, and that
     the next pass starts the rest. Accepted.
- **tui** (sonnet) — approve-with-changes, 54k tokens, 40 s.
  1. [low] The closing line "interrupted after the watch" suggests the watch
     finished. Accepted: reworded.
- **unix** (sonnet) — approve-with-changes, 60k tokens, 41 s.
  1. [medium] The herdr sweep still runs after a signal and can open the slots
     pane. Accepted: skipped.
  2. [low] Same as backend 1. Accepted.

## Round 2 (body a398cc21651f)

- **backend** — approve-with-changes, 48k tokens, 34 s. Round-1 findings
  resolved.
  1. [low] The sweep skip has no Verification entry. Carried into
     implementation.
  2. [low] The Picture omits the sweep. Carried into implementation.
- **lang:rust** — approve, 31k tokens, 20 s.
- **tui** — approve, 28k tokens, 22 s.
- **unix** — approve, 25k tokens, 20 s.

## Codex (gpt-6-astra)

Approve-with-changes.

1. [low] The recovery check runs `watch --all --resume`, not `tick` again.
   Carried, kept as it is: `tick` calls the same `watch_command`, and a second
   whole tick would start the detached `stranded` pass from a test.
