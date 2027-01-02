+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# procs.rs and stranded repository.rs grew past 200 lines in 30 days

## Question

greenspotter-size warns that `procs.rs` and `stranded/repository.rs` grew more than 200 lines in 30 days. The gate only warns, so nothing fails. Should `procs.rs` be split below the limit with behaviour unchanged, or waived with a `holds-until:` line and a reason? `brisk-seal` already covers `repository.rs`, so that file stays with it.

## Look at

- `crates/greenlift/src/procs.rs`: its growth over the last 30 days (git log) and what `greenspotter-size` reports for it.
- `docs/programmes/follow-ups/brisk-seal-split-stranded-repository-rs-or-waive-its-size.md`: the open ticket for `repository.rs`.

## Answer looks like

`procs.rs` is either split below the size limit with behaviour unchanged, or waived with a `holds-until:` line and a reason. The `greenspotter-size` run on the change shows no warning for it. The `repository.rs` part is left to `brisk-seal`.
