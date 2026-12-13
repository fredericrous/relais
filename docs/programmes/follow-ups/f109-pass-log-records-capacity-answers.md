+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Record each drive pass's capacity answer so the ticket-wait measure can run

## Question

Filed from f70's Resolution (closed 2026-12-13, PR #930). The measure of how long ticket drivers waited
after v0.105.0 could not be computed, and the hours follow-ups yielded cannot be derived either. Nothing
retains what the drive answered at each pass:

- `<state dir>/programme-wants/` holds one record per map, overwritten in place, with no `demand` or
  `cushion` history.
- The drive's `pass.log` lines are `launched`, `done`, `stale run` and per-pass count lines (`pass`, `skipped`, `failed`) only. No `free: 0` or
  `waiting: … (leaving slots to …)` line is written, and the oldest log starts 2026-12-10, after the
  release, so there is no baseline.
- `launches/<id>.json` carry no claim-time pair, so a wait cannot be measured per ticket.
- `claims/` keeps only live claims.

Should each pass write its capacity answer (free slots, demand, cushion, whether a ticket was claimed)
to `pass.log`, and should a launch record carry the claim time, so the f70 measure can run?

## Look at

- `docs/programmes/follow-ups/f70-ticket-demand-wait-measure.md`: its Resolution names the missing records.
- `crates/relais/src/cli/programme/drive.rs`: `pass_log` and `log_pass` write `pass.log`. `crates/relais/src/programme/drive.rs` names the state directory.
- `crates/relais/src/programme/wants.rs`: the wants record, one file per map.
- `docs/plans/2026-12-06-tickets-before-follow-ups.md`: the ADR-0017 formula the answers feed.

## Answer looks like

A Resolution that names the line format written per pass and the launch-record field added, with one
sample line, and says whether wants history is kept. Then rerun the f70 measure over a fresh 7 days
against a baseline taken from the same record, and record the three numbers and a verdict on ADR-0017.
