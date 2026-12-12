+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
due = "2027-03-03"
+++
# The chrono ignore expires 2027-03-10

## Question

f53 ignored RUSTSEC-2026-0543 (chrono is unmaintained, no patched version) in `.cargo/audit.toml` until 2027-03-10. Is there now a chrono release the advisory no longer covers, or should relais move off chrono (`jiff` was named; 238 `chrono::` calls in 92 files across eight crates, so a programme), or is the ignore re-dated with a reason?

## Look at

- `.cargo/audit.toml`: the `holds-until` comment beside the id.
- `cargo audit` on `origin/main` with the ignore removed, and the advisory text for RUSTSEC-2026-0543.

## Answer looks like

One of: a chrono bump that clears the advisory; a programme map to migrate off chrono; or a new `holds-until` date and reason in `.cargo/audit.toml`.
