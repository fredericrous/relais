+++
type = "task"
mode = "hitl"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Build the dev profile without debuginfo

## Question

t20 found that `debug = 0` is the one lever that brings a one-line edit in
`verify/` and `runner/` under the Destination's 10 s. Its estimates are
7.4 s and 6.7-9.7 s, scaled from t18's quiet median, because no slot-quiet
host was found during t20. Add `[profile.dev] debug = 0` to the workspace
`Cargo.toml`, with a comment that names t20 and the trade: backtraces lose
file and line numbers, and `line-tables-only` is the fallback if that hurts.
Then confirm the target on a quiet host.

## Look at

- t20's Resolution (`t20-rebuild-target-lever.md`): the levers, the ratios,
  and why the claim is an estimate.
- t18's Resolution (`t18-quiet-rebuild-remeasure.md`): the method.
- The workspace `Cargo.toml`.

## Answer looks like

- The profile change, with its comment, merged.
- On a slot-quiet host (`greengate slots` shows no holder), t18's method
  (three samples, median, with the one-minute load recorded) gives 10 s or
  less for `crates/relais/src/runner/mod.rs` and
  `crates/greenlift-verify/src/repo.rs`. Measure only when the host is
  quiet: record the waits that found no quiet window rather than sampling
  under load.
- If either file is over 10 s, hold the ticket for the person: either the
  target moves, or the next lever is charted (moving `runner`'s tests out of
  the lib's test build, about 10 %).

## Waits

The profile change merged on 2026-12-10 (#804). These windows did not count.

- 2026-12-10, before the merge: 1 of 3 slots held. Not tried.
- 2026-12-10, evening: 2 of 3 held, load 20-29.5, over about an hour of checks.
  Not tried.
- 2026-12-11 12:37-12:45, at origin/main 78a9997d9 (t26 and t27 in), in a
  fresh worktree warmed by one full build (260 s). Slots were 0 of 3 at the
  start, but the one-minute load rose to 33-63 during the samples, from work
  outside the slot queue (other sessions' `rustc` and `clippy-driver`, and an
  iOS simulator app at about 76 % CPU). Slots read 0 of 3 for the `runner/`
  samples and 1 of 3 for the `repo.rs` samples. The samples were `runner/mod.rs`
  29.3, 23.9 and 26.9 s, and `repo.rs` 46.5, 44.1 and 27.6 s. t18's quiet
  figures were taken at load 5.7-7.8, so these are not a measurement of the
  target. The ticket stays open.
- 2026-12-13 02:28-03:38, at origin/main 673eca7f4: two tries discarded
  (the load rose to 17-85 during the warm build or the samples). One sample
  at load 4.3-5.8 read `runner/mod.rs` 21.1 s. The hourly worktree sweep then
  removed the measurement worktree while cargo was building in it (a clean
  checkout on origin/main, idle 30 minutes): the sweep does not check for a
  process at work in a worktree.

## Measurement

2026-12-13 09:14-09:16, at origin/main af9351826, in a worktree warmed by one
full build. `greengate slots` showed no holder before every sample, and the
one-minute load stayed between 2.7 and 7.6 (t18's quiet figures: 5.7-7.8).

| file edited                          | samples (s)       | median |
| ------------------------------------ | ----------------- | ------ |
| `crates/relais/src/runner/mod.rs`    | 10.7, 10.4, 10.6  | 10.6 s |
| `crates/greenlift-verify/src/repo.rs` | 12.7, 11.8, 11.5  | 11.8 s |

Three earlier quiet tries that morning were discarded when the load rose past
8 mid-run; their `runner/mod.rs` samples (12.1-13.5 s) agree.

Both medians are over the 10 s target, by 6 % and 18 %. t20's estimates
(7.4 s and 6.7-9.7 s) were optimistic: `debug = 0` helps, but alone it does
not reach the target.

## Resolution

gist: `debug = 0` brings a one-line edit to 10.6 s (`runner/mod.rs`) and 11.8 s (`repo.rs`) on a quiet host; the person moved the rebuild target from 10 s to 12 s, which both meet, and no further lever is charted.

decided-by: person (2026-12-13, option 1 of "Held on the person"); reopen: set status = "open" in docs/programmes/relais-modularise/t25-dev-profile-no-debuginfo.md

- The profile change merged as #804; the measurement is above.
- The programme's rebuild target is now 12 s (the map's Decisions line for
  t02 says so). The 1-2 s gap to 10 s did not justify moving `runner`'s tests
  out of the lib's test build, the next lever t20 named (about 10 %, and no
  figure for `repo.rs`, which sits upstream in `greenlift-verify`).
- Reopen, or chart that lever, if a quiet-host median goes over 12 s.
