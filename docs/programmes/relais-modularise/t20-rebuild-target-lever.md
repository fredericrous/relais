+++
type = "research"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# What brings a one-line edit's rebuild under 10 s

## Question

The Destination's first target is a rebuild of at most 10 s after a one-line
edit in `verify/` or `runner/`. After the seven crate cuts, t18 measured
11.4 s for `greenlift-verify/src/repo.rs` and 10.2 s for
`relais/src/runner/mod.rs`. Edits in `greenlift-core` and `greenlift-policy`
take 17 s, because every crate above them rebuilds. Neither the cuts nor the
file splits charted beside this ticket were sized to that target. Which
change, measured, gets `verify/` and `runner/` to 10 s or less? Candidates
include codegen settings for the dev profile (`codegen-units`,
`incremental`, `debug`), the linker, a further cut out of `relais`, and
narrowing `greenlift-core`'s public surface. Rank them by measured effect,
not by expectation.

## Look at

- t18's Resolution (`t18-quiet-rebuild-remeasure.md`): the method, the
  samples and the host conditions.
- t01's Baseline section (`t01-coupling-map.md`): the 23-29 s starting point.
- `Cargo.toml` (workspace profiles) and `.cargo/config.toml` if present.
- `cargo build -p relais --tests --timings` on a slot-quiet host
  (`greengate slots` shows no holder): where the time goes after a one-line
  edit in each of the four t18 files.

## Answer looks like

- A `--timings` breakdown for each of the four t18 files: which units
  rebuild and how long each one takes.
- Each candidate lever tried in a scratch worktree with t18's method (three
  samples, median), and the change it made, in a table.
- The lever, or combination, that reaches 10 s or less for `verify/` and
  `runner/`, as a follow-up task ticket in this map. If none does, a ruling
  that says so, and whether the target moves (that is the person's call:
  hold the ticket).

## Resolution

gist: `debug = 0` in the dev profile is the one lever that brings both `verify/` and `runner/` under 10 s (est. 6.7-9.7 s and 7.4 s on a quiet host); the linker, `line-tables-only`, a further cut and narrowing `greenlift-core` do not.

Measured 2026-12-10 at origin/main fd3fb1528, in a scratch worktree, one warm target directory per lever (lever set by `CARGO_PROFILE_DEV_DEBUG` / `RUSTFLAGS`, so no lever rebuilt another's dependencies). Method: t18's, a comment line appended and `cargo build -p relais --tests --timings`, three samples per file, median. Two additions: an untimed settle build before each sample, so a sample rebuilds only its own edit, and the levers interleaved round by round, so load drift falls on all of them alike.

**Host conditions — read before the numbers.** The host was never slot-quiet: the follow-ups drive held 2-3 slots for the whole session, and 40 minutes of waiting for `0 of 3 held` and load below 8 found no window. The samples ran inside one held slot, at full jobs (`CARGO_BUILD_JOBS` unset, as t18's unqueued builds), with the one-minute load at 10-25. Absolute times are therefore about 2-2.5× t18's; the ranking rests on the ratio of each lever to `base` in the same run, and the quiet figures below are t18's quiet median scaled by that ratio: estimates, not measurements.

### Where the time goes

`--timings`, one sample per file, full jobs (seconds, at load 11-22):

Units overlap (pipelined compilation), so their durations do not add up to the critical path.

| Edit in | Units rebuilt (duration) | Critical path |
| --- | --- | --- |
| `relais/src/runner/mod.rs` | relais lib (test) 15.2, relais lib 6.2, bin `relais` (test) 6.0, bin `relais` 5.2, test `it` 4.9, 9 other integration tests 0.9-2.1 each | lib (test), 15.2 of 18.4 |
| `greenlift-verify/src/repo.rs` | greenlift-verify 2.0, greenlift-report 1.3, then the same relais units: lib (test) 16.0, lib 7.2, bin (test) 6.6, bin 6.8, `it` 3.6, 9 others | verify → report → lib (test), 19.1 of 21.7 |
| `greenlift-core/src/ids.rs` | all seven `greenlift-*` crates in a chain (core 2.8, policy 2.6, admission 3.7, ledger 3.3, routing 5.2, verify 3.3, report 1.5: 17 s before relais starts), then the relais units (lib (test) 17.7) | the seven-crate chain, then lib (test), 35 of 36.7 |
| `greenlift-policy/src/outcome.rs` | six crates from policy up (17 s), then the relais units (lib (test) 19.5) | as for core |

The critical unit is the relais library compiled as its unit-test binary, `lib (test)`: about 2.4× the plain library, because it carries the inline tests (`runner/tests` alone is 27.5k lines). It costs the same whatever the edit (15-16 s for both `runner` and `verify`), so `verify/`'s extra second is the verify → report chain ahead of it. The CLI (30k lines in `main.rs`'s `mod cli`) is compiled twice, as bin and bin (test), but runs beside lib (test), not after it.

### Levers

Medians of three, wall seconds at load 10-25, same run as `base` (core/policy edits: base only, 39.6 s and 45.0 s, as their target is not the 10 s one):

| Lever | `runner/mod.rs` | vs base | `repo.rs` | vs base | est. quiet (runner / verify) |
| --- | --- | --- | --- | --- | --- |
| base (dev profile as is: `debug = 2`, incremental, 256 CGUs, Apple `ld`) | 24.6 (18.5-24.9) | — | 31.8 (21.9-41.1) | — | 10.2 / 11.4 (t18, measured) |
| `debug = 0` | 17.9 (15.7-20.0) | −27 % | 18.6 (17.0-19.5) | −42 % | **7.4 / 6.7-9.7**² |
| `debug = "line-tables-only"` | 24.3 (18.5-26.0) | −1 % | 21.5 (19.6-24.6) | −32 % | 10.1 / 7.7 |
| `ld64.lld` (Homebrew LLVM) | 25.2 (19.6-27.0) | +2 % | 26.1 (22.3-28.5) | −18 % | 10.4 / 9.4 |
| `line-tables-only` + `ld64.lld` | 25.9 (21.7-41.7) | +5 % | 29.1 (22.4-29.6) | −8 % | 10.7 / 10.4 |
| Proxy for a further cut: `runner`'s 27.5k test lines compiled out of lib (test)¹ | 25.8 vs 28.7 | −10 % | 32.6 vs 36.6 | −11 % | 9.2 / 10.2 |
| Floor: `cargo check -p relais --tests` (no codegen, no link) | 10.4 | −58 % | 11.6 | −64 % | 4.3 / 4.2 |

¹ Paired with its own `base` samples in a later, busier run, hence the different base figures.

² `repo.rs`'s base samples spread from 21.9 to 41.1 s, so its ratios are the least sure in the table: against base's lowest sample `debug = 0` gives 9.7 s, and at `runner`'s ratio 8.3 s. The same spread makes the `line-tables-only` and `lld` gains on `repo.rs` (−32 %, −18 %), against none on `runner`, more likely noise than a real difference: the relais units they act on are the same for both edits.

CPU seconds (user + system, less sensitive to load) agree on the order: `debug = 0` cut the build's CPU by 17 % on both files (65 → 54, 71 → 59); `lld` by 11-15 % on CPU but not on wall; `line-tables-only` by 3-11 %.

Not built and sampled; ruled out on the data, or by expectation where marked:

- **Narrowing `greenlift-core`'s public surface:** no core or policy unit rebuilds after a `runner` or `verify` edit (table above), so its effect on this target is zero. It would only touch the 17 s core/policy edits, which the target does not name.
- **A further crate cut out of `relais`:** the relais units cost the same whether the edit is inside relais or in a crate below it (lib (test) 15-16 s either way), and `verify`, already cut, is the slower of the two. A cut that moves code *with its tests* out of relais shrinks lib (test), and the proxy measures the most that `runner`'s tests can give: about 10 %, after which bin (test) and bin become the critical path. Not enough alone.
- **`codegen-units` / `incremental` (by expectation, not measured):** dev already builds incrementally with 256 codegen units. The check floor (4.3 s quiet) leaves about 6 s of codegen and link per rebuild, and `debug = 0` already removes most of what is debuginfo in it; fewer units would only serialise what remains.

### Ruling

`debug = 0` for the dev profile (which `cargo test` inherits) is the lever: it is the only one that moves both files by more than the 10 s gap, and its estimated quiet times (7.4 s `runner`, 6.7-9.7 s `verify`) are under the target even at the least favourable base sample, though `verify` without much margin. Its cost: test and debugger backtraces lose file and line numbers (function names stay; a panic's own `file:line` comes from `Location`, not debuginfo, and stays). `line-tables-only` keeps line numbers, but its measured effect is mixed (none on `runner`; −32 % on `verify`, within that file's noise). `lld` is not worth a Homebrew-only linker in `.cargo/config.toml`.

Because the host was never quiet, the ≤ 10 s claim is an estimate; the follow-up below confirms it.

### Follow-up for the driver to chart (task)

**Dev profile without debuginfo.** Add `[profile.dev] debug = 0` to the workspace `Cargo.toml`, with a comment naming this ticket and the trade (no line numbers in backtraces; `line-tables-only` is the fallback if that bites). Acceptance: on a slot-quiet host (`greengate slots` shows no holder), t18's method (three samples, median) gives ≤ 10 s for `crates/relais/src/runner/mod.rs` and `crates/greenlift-verify/src/repo.rs`, recorded in the ticket with the host load. If either file lands above 10 s, hold the ticket for the person: the target moves, or the next lever (moving `runner`'s tests out of lib (test), about 10 %) is charted.
