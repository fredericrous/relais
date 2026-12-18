# Full reviews: Main is red guard for the drive

Round 1 (sonnet-5-5, all approve-with-changes): rust 8 findings (28k, 30 s); po 6 (23k, 25 s); architect 5 (24k, 29 s); tui 7 (23k, 25 s); backend 8 (28k, 41 s); unix 6 (24k, 30 s). Accepted all but po#2 (fail open after 6 h: rejected, it restores the launch storm; `main_red_stuck` instead), po#3 (handled by the mode work), po#5 and backend#8 (one PR; phases are commits).

Round 2: rust approve-with-changes (38k); po approve-with-changes (32k); tui approve-with-changes (34k); unix approve (32k); backend approve-with-changes, blocker A (event key retry) fixed; architect blocker 1 (ADR-0111 merge block in rnd) fixed by option (a). Backend and architect re-ran on the final body: architect approve (40k), backend approve-with-changes (50k).

Carried into implementation (no body edit after round 2):
- Dry-run summary says `repair would be queued`, not `repair queued`, in the Phase 3 test and the pilot (tui, backend, architect).
- `(1 job)` / `(<n> jobs)` pluralised (rust, po, tui, unix).
- `next-id` ships with Phase 3 (one PR); drop "may ship separately" (backend D).
- `next-id` uses the same 10 s kill-on-timeout as the CI source (tui).
- Re-run attempt rule is an inference: `filter=latest` hides attempt 1; a re-run flake that fails again is red after one run — say so in code docs (rust A).
- The `set mode` parse lives in `crates/greenlift-programme/src/programme/load.rs`, with tests: no line is `rnd`, unreadable is `maintenance`, an `rnd` brief never carries `HELD wait: main red` (backend 1).
- Mixed-mode ticket: any non-`rnd` repo gives `HELD wait: main red` (architect).
- `n` in the event key counts only terminal non-DONE runs (architect).
- `.filed` re-claim race across maps: clear by rename to `.filed.retry`, only the renamer re-claims, or let the store key decide (unix 7).
- Sweep `*.tmp` older than 1 h in `main-ci/` on refresh (unix 8).
- `main_red` report marker re-announces when the job set changes; `.filed` does not (rust B, backend E).
- `list` JSON key may be `main_ci` (rust C); `main_red_stuck` shown in `list` (po); the per-day cap value named in the code docs (po).
- Picture: add the `rnd` line (backend 2).
