+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The owner-record test hits "Text file busy" on Linux

## Question

`programme::owner_record::tests::a_release_maps_exits_and_words_its_warnings_on_one_line` flaked with `Spawn("Text file busy (os error 26)")` in the v0.111.0 release run 49063059216 (ubuntu). Its `script()` helper writes a script and executes it without `greenlift_core::test_support::prime_script` (inbox, 2026-12-13). This is the shared-fixed-resource case of `tests.holds-under-load` (ADR-0113).

## Look at

- `script()` in the owner_record tests, and `greenlift_core::test_support::prime_script`, which other tests use for the same write-then-exec race.
- Other test helpers in the workspace that write and exec a script without it (`grep` for the pattern).

## Answer looks like

The helper goes through `prime_script` (or the shared helper replaces it), every other write-then-exec helper found does too, and the test passes 20 runs in a row on Linux under load.

## Resolution
