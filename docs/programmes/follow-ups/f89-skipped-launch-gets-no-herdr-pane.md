+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A launch the herdr skip stamp skips gets no pane, and its failure logs once

## Question

t38 made a hung herdr cost a tick one wait: after a herdr failure, launches in the next 55 s skip herdr with no call. A skipped launch opens no pane, so the person cannot follow that session in herdr, and the watch log holds only the first failure's cause line. Should a skipped launch still get its pane (for example reconciled by the next launch in the same tab once the stamp lapses), and should each skipped launch leave a line in the log?

## Look at

- t38's Resolution and `crates/relais/src/programme/herdr.rs` (`skip_stamped`, `stamp_skip`), with `crates/relais/src/cli/programme/launch.rs` (`open_viewer_with`).
- t35's Resolution, item 1 (a pane for every detached launch) and item 5 (the cause written once per tick).

## Answer looks like

Either a merged change in which a launch the stamp skipped still gets its pane, with a test that a skipped launch is paned once herdr answers; or a Resolution that says why a skipped launch stays without one. Plus a decision on whether each skip is logged.

## Resolution

gist: a launch the herdr skip stamp skips is queued and gets its pane when herdr next answers, and each skip is logged.

A skipped launch appends itself (tab, ticket, session, cwd) to `<watch>/herdr-pending` and writes one watch-log line, `herdr: skipped, a failure was stamped; <ticket> gets its pane when herdr answers`. A launch whose herdr call fails is queued too. The next launch that reaches herdr and succeeds opens the queued panes after its own through the same `herdr::open`; the first refusal re-queues the rest and stamps the skip. The queue keeps the 12 newest entries under a day old. A pane opened late runs `programme follow <session>`, which reads the transcript, so a session that already ended still shows. The skipped line is per launch, unlike the cause line (once per tick), because it names the ticket. Test: `a_skipped_launch_is_logged_and_paned_once_herdr_answers`. Plan: `docs/plans/2026-12-12-skipped-launch-gets-herdr-pane.md`.
