+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
due = "2026-12-08"
+++
# A week of relais slot waits through greengate's loop

## Question

t05 moved relais's host-slot wait into greengate's one loop. Seven days
after the relais release that carries t05 (re-date this ticket if that
release is later than 2026-12-01), compare relais's waits with the 7 days
before it:

- the share of relais rows in `waits.jsonl` ending `stalled` or `io_error`;
- from the run events, not `waits.jsonl` (that path writes no row), the
  number of `EnvironmentWarning` events with `what` `host_slots_off` whose
  detail contains "a host slot could not be locked".

Record both before-counts first. If either more than doubles, on at least
3 rows, revert t05's relais commit (`refactor(verify): wait through
greengate's loop`).

## Look at

- `$GREENHARNESS_SLOT_DIR` or `/tmp/greenharness-slots-<uid>/waits.jsonl`,
  rows with `"tool":"relais"`.
- The relais run directories' `events.jsonl`.
- [t05](t05-wait-loop-cancel-seam.md)'s Resolution.

## Answer looks like

Both counts before and after the release, the ratio of each, and keep or
revert.

## Resolution

**Keep** t05's loop. Neither measure doubled. The unreadable count and the
lock-failure count stayed at 0, and the stalled count fell. Measured
2026-12-09.

- **Release and windows.** t05 merged as 28a2f9b23 (#641). The first
  release that carries it is **v0.94.0**, tagged 2026-11-28 05:07 +0100,
  which is earlier than 2026-12-01, so the ticket keeps its date. The
  before window runs from 2026-11-21 04:07 to 2026-11-28 04:07 UTC, the
  after window from 2026-11-28 04:07 to 2026-12-05 04:07 UTC.
- **`waits.jsonl` has no rows for either window. The data was lost, not
  zero.**
  - greenharness-slots 5.5.0 and 6.2.0 (relais v0.94.0 to v0.102.0) wrote
    the journal in the `/tmp/greenharness-slots-<uid>` slot directory.
  - 6.13.0 (relais v0.103.0, 2026-12-06) moved it to
    `~/.local/state/greenharness-slots/waits.jsonl`. relais's rows there
    begin 2026-12-06.
  - The `/tmp` slot directory was recreated on 2026-12-07 (a reboot), so
    the earlier journal is gone.
  - Corroboration only, after both windows: from 2026-12-06 to 2026-12-09
    the new journal holds 261 relais rows (131 `admitted`, 130 `released`).
    None of them is `deferred` with `stalled` or `io_error`.
- **Measure 1, taken from the run events instead.** relais emits one event
  for each journal end that matters here (`verify/heavy.rs`):
  - a `stalled` row has a `decision` event `admission_queue_ended` whose
    reason starts "the host slot line made no progress";
  - an `io_error` row has a `decision` event `admission_queue_unreadable`.

  The run directories under `~/.local/state/relais/runs` cover both windows
  in full: 112 and 127 runs, the same counts as the ledger's `runs` table,
  so nothing was pruned. Counts:

  | | before (112 runs) | after (127 runs) | ratio |
  |---|---|---|---|
  | stalled (distinct runs) | 23 | 9 | 0.39 |
  | unreadable | 0 | 0 | — |

  These are counts per run, not the journal's share of rows. Admitted waits
  emit no event, so the run events give no row denominator.
- **Measure 2.** `environment_warning` events with `what` `host_slots_off`
  whose detail contains "a host slot could not be locked" (a phrase that
  exists since #343, before t05): **0 before** (112 runs), **0 after** (127
  runs). The only `host_slots_off` event in any run directory is from
  2026-10-24, with other wording.
- **Ratios.** Stalled fell to 0.39 of its earlier count. The two other
  counts went from 0 to 0. Neither reaches "more than doubles on at least 3
  rows", so the revert does not apply.
- **Follow-ups (for the driver):**
  - The Look-at path `/tmp/greenharness-slots-<uid>/waits.jsonl` is stale
    since greenharness-slots 6.13.0. The journal now lives under
    `$XDG_STATE_HOME`, or else `~/.local/state`.
  - A week-count ticket that reads a journal in `/tmp` can lose its before
    window to a reboot. It should record its before-count as soon as it is
    charted.
