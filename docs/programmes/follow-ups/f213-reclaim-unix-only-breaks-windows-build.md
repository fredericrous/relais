+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Gate reclaim.rs's unix-only uid reads so the Windows build compiles

## Question

main's CI has been red on `test (windows-latest)` since the t48 merge (a0fe99051): `crates/greenlift-programme/src/programme/reclaim.rs` uses `std::os::unix::fs::MetadataExt` (lines 666 and 709, `tmp_candidates` and `tmp_entries`), which does not build on Windows. Every open PR, f184's #1131 included, fails the same check. How should the uid-owner check be gated so Windows compiles?

## Look at

- `reclaim.rs` `tmp_candidates` and `tmp_entries`: the `.uid()` reads.
- How other crates gate unix-only code (`#[cfg(unix)]`).

## Answer looks like

A `#[cfg(unix)]` gate (with a Windows stub that reclaims nothing, or an owner check that compiles on both), and `test (windows-latest)` green on main.

## Resolution
