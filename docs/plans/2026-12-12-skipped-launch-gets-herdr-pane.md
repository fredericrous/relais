---
status: open
branch: prog/follow-ups/f89-skipped-launch-gets-no-herdr-pane
repos: [relais]
ticket: relais:follow-ups/f89-skipped-launch-gets-no-herdr-pane
---
# A launch the herdr skip stamp skips still gets its pane

## Goal

After a herdr failure, launches in the next 55 s skip herdr (t38), so they
get no pane and leave no log line. Decision: a skipped launch is queued, and
the next launch that reaches herdr and succeeds opens the queued panes too;
each skip whose queue entry is written leaves one line in the watch log (a write that fails, rare, is silent: a viewer never fails a launch).

## Approach

- `herdr.rs`: `Pending` (tab label, ticket, session, cwd, at) kept in
  `<watch>/herdr-pending` as JSON lines; `queue_pending` and `take_pending`
  (drops entries older than a day, keeps at most 12 newest).
- `launch.rs` `open_pane_for` (launches only; a resume never queues): a skipped launch queues itself and logs
  `herdr: skipped; <ticket> gets its pane when herdr answers`. After a
  successful open, the queue is taken and each entry opened through the same
  `herdr::open`; one that fails is queued again and stamps the skip. A launch whose own herdr call fails is queued like a skipped one.
- Any open that reaches herdr (a resume too) drains the queue oldest first and
  stops at the first refusal, re-queueing it and the rest. The queued command
  is built when queued, with the then-current executable.
- The pane runs `programme follow <session>`, which reads the transcript,
  so a pane opened after the session ended still shows it.

## Verification

- Test: a launch skipped under the stamp is queued and logged; once the
  stamp lapses, the next launch against a herdr that answers opens panes for
  both.
- `cargo test -p relais herdr`, `cargo clippy`, `cargo fmt --check`.

## Code review

backend, lang:rust
