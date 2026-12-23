+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# check reports id findings as typed data

## Question

`scripts/check-programmes.sh`, the `programmes` CI gate, decides by grepping the human-readable warning text of `relais programme check` ("is also used by", "was never allocated", "added after the allocator", "unverified: id refs not fetched"). The CLI's human output is not a stable interface, and a test is all that keeps a reworded message from passing the gate. Should `check` report the id findings as typed data instead: a `--json` row with a `kind` field (`duplicate`, `never_allocated`, `numbered_after_allocator`, `unverified`), or a flag such as `--deny-id-problems` that turns them into exit 2 and 23 itself, so the script stops parsing prose?

Ceiling: decide before rapid-fudge puts the gate into another repository's CI. Each copy of the script would otherwise pin the message text on its own.

## Look at

`scripts/check-programmes.sh`; `crates/relais/src/cli/programme/check.rs` (warnings, `Format::Json`); `crates/greenlift-programme/src/programme/analysis.rs` `id_allocation`, `duplicate_ids`; the gate test in `crates/relais/tests/it/programme_ids.rs`.

## Answer looks like

The gate reads a typed signal (JSON `kind` or a deny flag), and the script no longer greps message text. The gate test still passes with exit 0, 2 and 23, and a reworded message no longer changes the gate's result.
