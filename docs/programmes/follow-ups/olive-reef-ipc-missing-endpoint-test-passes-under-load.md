+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# ipc missing-endpoint test passes under load

## Question

`ipc::tests::a_missing_endpoint_is_not_found_and_a_stale_one_is_refused`
failed once during a full test run of the greenlift crates and passed when
run alone. It fails under load.

What timing does the test lean on, and how does it stop depending on it?

## Look at

- The `ipc` module's tests in `crates/greenlift` (find the test by name).

## Answer looks like

A merged PR in which the test does not depend on timing, and passes in a
loaded full run (for example several runs of the crate's tests in parallel).

Found by thin-pier's session (PR #1587).

Seen again on CI (2026-12-29): `test (macos-15-intel)` of the push-to-main
run 52588435408 (e88fdcde56, PR #1643) failed on this test alone, 1389
passed. Main is red on macOS until it is fixed. Reported by quirky-button's
session.
