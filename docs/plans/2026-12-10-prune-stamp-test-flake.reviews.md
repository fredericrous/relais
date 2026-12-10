# Full reviews (reference): Prune stamp test: inherited lock, not the clock

Reviews of [2026-12-10-prune-stamp-test-flake.md](2026-12-10-prune-stamp-test-flake.md).

## Round 1 (body e15c9bacc0a2, 693 words)

- **backend** (sonnet, 29k, 45 s): approve-with-changes.
  1. high, accepted: the paused child copies every descriptor in the test binary; `#[ignore]` the repro and run it alone.
  2. high, accepted: the child's own copy of the release write end means no EOF; close it in the hook.
  3. medium, accepted: the "red without the fix" row could not go red as written.
  4. medium, rejected: a load baseline; the deterministic repro is the baseline, and the host scheduling that showed 3 failures took weeks.
  5. medium, accepted: add `unix` to the Code review line.
- **lang:rust** (sonnet, 30k, 45 s): approve-with-changes.
  1. high, accepted: make the last call while the child is still paused, released by a second thread.
  2. medium, accepted: close-on-exec pipes, close the release write end in the hook.
  3. medium, accepted: `#[cfg(unix)]` (libc is a unix-only dev-dependency).
- **tui** (sonnet, 14k, 14 s): approve-with-changes.
  1. medium, accepted: a failing assert could hang `cargo test`; drop guard plus closed pipe ends.
- **unix** (sonnet, 23k, 39 s): approve-with-changes.
  1. high, accepted: as tui 1 and rust 2.
  2. medium, accepted: bound the wait for the fork byte (`poll`).
  3. low, rejected: `Command::status` already waits for and reaps the child.
  4. low, accepted: the copied descriptors are held milliseconds, not microseconds.

## Round 2 (body d2bf73024253, 812 words)

- **backend** (sonnet, 33k, 17 s): approve. Lows carried into implementation: the loop row's title, `pgrep -x true` replaced by the child's exit status, a longer release delay (done: 500 ms).
- **lang:rust** (sonnet, 34k, 13 s): approve-with-changes. 1 high, accepted: `--exact` needs the full test path. 2 low, carried: the `#[ignore]` reason (done).
- **tui** (sonnet, 17k, 8 s): approve-with-changes. 2 high, accepted (same as lang:rust 1), applied.
- **unix** (sonnet, 27k, 13 s): approve. 1 low, carried: say never `--include-ignored` (done, in the doc comment).

## Round 2 re-bind (body 552b840ce52e, 828 words)

- **backend** (sonnet, 35k, 36 s): approve; the full-path edit resolved, no new blocker.
