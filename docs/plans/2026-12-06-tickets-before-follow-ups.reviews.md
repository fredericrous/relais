# Full reviews: tickets before follow-ups

- **Round 1** (the reserve + yield body). All six seats returned approve-with-changes (15–23k tokens, 16–27 s each).
  - The finding every seat shared: a corrupt want record never expired.
  - Other findings, all folded in: `--ready` makes the command write; the atomic write and key encoding; the version-skew retry; the explain lines in both branches; the warnings in `--json` mode; clearing demand at the drive's end; the ADR narrowing ADR-0095.
  - Rejected: po#5, splitting the ADR commit (one PR lands both phases).
- **Person, after round 1:** "can we get a more intelligent behavior?" They chose demand-aware.
- **Round 2** (the demand-aware body). All six seats returned approve-with-changes (27–39k tokens, 15–29 s each).
  - High findings (po, architect, rust): the cushion had no liveness signal, and the repository scan had no cost bound. Fixed by dropping the scan; a fresh want record now marks a live driver.
  - backend: use max(demand, cushion), and apply the cushion only at cap ≥ 2. Applied.
- **Codex** (final review): rework.
  - high: free slots that were seen but not yet claimed could be taken by both drivers. Fixed: demand is the whole unclaimed ready count.
  - high: a live driver's record could age out. Fixed: the drive refreshes every 2 min while it has a backlog.
  - medium: which map statuses may record demand. Fixed: runnable maps only.
- **Backend, final:** approve (45k tokens, 13 s).

**Carried into implementation** (put them in the PR description):

- **tui:** `explain` reads `standing map: <n> held for ticket demand (a, b, +N more)` and `1 held as cushion`. The waiting line gives `(holding a slot for ticket work)` when only the cushion applies. A young corrupt record counts as ready 1.
- **unix and rust:** retry without `--ready` only on exit 2 with "unexpected argument" on stderr, and print `ticket demand not recorded (upgrade relais)` once. `write` sweeps `*.tmp` files older than 1 h. Tests name the env var for the state dir. The Freshness bullet says SIGKILL is covered by the 5-minute window. One shared constant pairs the 2-minute recheck with the 5-minute window. The unclaimed-but-seen race is accepted and corrected at the next refresh.
- **po:**
  - Baseline: the median wait over the 7 days before release, taken from launch records.
  - Revisit if the p90 wait is not below that baseline, or if follow-ups sit at free 0 for more than half the hours while no ticket is claimed.
  - Warn once when a standing map is given `--ready`.
- **architect:** state in the `--json` contract docs that `--ready` writes.
- **backend:**
  - Reword the `--ready` help text.
  - The Picture prose's "at least one slot" holds only at cap ≥ 2.
  - `n` counts only the tickets the drive could start now.
