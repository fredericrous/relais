# Full reviews: Split coordinator mod along its jobs

All seats ran on sonnet-5-5. codex: not installed.

## Round 1 (body cb88ccdcfa0d, 1064 words)

- **architect**, approve-with-changes (38k, 36 s):
  1. [high] `lock_state`/`deliver_signals` in `connection.rs` would close the cycles connection<->loops and connection<->seats. Accepted: both stay in mod.rs.
  2. [low] Place `DAEMON_LOG`; `DESCRIPTOR_*` belong to the accept loop. Accepted.
- **backend**, approve-with-changes (31k, 48 s):
  1. [medium] Make the Windows CI leg the check. Accepted.
  2. [low] `DESCRIPTOR_*` stay with `serve`. Accepted.
  3. [low] The saved name list includes the `pub use` lines. Accepted.
  4. [low] The Picture should show `log_line`/`stamped`. Accepted, reworded to fit 76 columns.
  5. [low] Give a size estimate per file, with a fallback. Accepted.
- **lang:rust**, approve-with-changes (40k, 63 s):
  1. [high] A `pub(crate) use` of a `pub(super)` item is E0364. Accepted.
  2. [medium] The Windows leg is the gate. Accepted.
  3. [low] `DESCRIPTOR_*`. Accepted, a duplicate.
  4. [note] Each child needs `use super::log_line` for the macro. Carried.
- **platform**, approve-with-changes (33k, 96 s):
  1. [blocking] The seats<->connection cycle through `lock_state`. Accepted.
  2. [high] seats.rs (909) cannot pass the size check. Accepted: it is exempt and gets a waiver.
  3. [medium] `full-ci` and the Windows conclusion. Accepted.
- **po**, approve-with-changes (24k, 34 s):
  1. [medium] Place the `DESCRIPTOR_*`/`ACCEPT_*` constants. Accepted.
  2. [medium] Say what `wire.rs` hides. Accepted.
  3. [low] Name the rollback triggers. Accepted.
- **tui**, approve (18k, 15 s):
  1. [low] The size loop must fail on an over-700 file (awk). Accepted.
- **unix**, approve-with-changes (31k, 98 s):
  1. [high] The seats<->connection cycle. Accepted, a duplicate.
  2. [low] The size loop exit status. Accepted.

## Round 2 (body 1049a4a24e63, 1275 words)

- architect: approve (45k, 14 s). Both findings resolved.
- lang:rust: approve-with-changes (48k, 17 s):
  5. [high] The private re-export is unused outside tests. Accepted, through platform's fix.
  6. [low] The size check can pass having counted nothing. Carried into implementation.
- backend: approve-with-changes (47k, 22 s):
  6. [medium] The waiver names a story that does not exist. Carried.
  7. [medium] The Goal and Resolution must name the seats.rs exception. Carried.
  8. [low] Name the exception for `answer_after_seats`. Carried.
- po: approve-with-changes (31k, 12 s):
  4. [medium] The waiver names a follow-up for the driver to file. Carried.
- tui: approve (25k, 10 s):
  2. [low] Use `pipefail` and `|| exit 1`, with an OVER line. Carried.
- platform: approve-with-changes (42k, 21 s):
  4. [high] Drop the re-export, and have `seats/tests.rs` import `connection::answer_after_seats` (a `#[cfg(test)]` use is a second top-level cfg(test), which the cycle scripts refuse). Accepted, applied by plan-apply.
  5. [low] Only `connection.rs` calls it. Accepted, in the same patch.
- unix: approve-with-changes (39k, 15 s):
  1. [low] A file the count cannot read must print as over the mark. Carried.

## Backend on the final body (37ee2b6e253f, 1291 words)

- backend: approve-with-changes (54k, 15 s). The mechanism of 8 is resolved. 6 and 7 are not resolved in the body, and they are carried into implementation:
  - the waiver gives the reason and a follow-up id, which the Resolution asks the driver to file;
  - the Goal exception and the two waivers are stated in the Resolution.
  
  9. [medium] Name the `answer_after_seats` exception in Behaviour and Verification. Carried: the name check skips it, and the Resolution says so.

Carried into implementation (8): rust 6, backend 6/7/8/9, po 4, tui 2, unix 1.
