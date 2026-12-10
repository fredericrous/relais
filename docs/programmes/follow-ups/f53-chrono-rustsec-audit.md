+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# RUSTSEC-2026-0543 on chrono warns on every land

## Question

Every land reports RUSTSEC-2026-0543 (chrono, unmaintained/unsound) as an audit warning (an-t30, 2026-11-26; still there at t09's land, now through greenlift-core, greenlift-policy and relais). Is there a fixed chrono release, or should the three crates move off the affected API?

## Look at

- `cargo audit` output on `origin/main`.
- The chrono uses in `crates/*/src` (timestamps only).

## Answer looks like

A chrono bump that clears the advisory, or a recorded ignore with its reason and an expiry, so the warning stops repeating.

## Resolution

gist: no chrono release clears it (all versions affected, unmaintained); `.cargo/audit.toml` ignores RUSTSEC-2026-0543 by id until 2027-03-10, with the reason.

- The advisory is `informational = "unmaintained"` with `patched = []`,
  and 0.4.45 is already the newest chrono. No bump clears it.
- Moving off chrono means 238 `chrono::` calls in 92 files across eight
  crates. It is sized for a programme, not for this ticket.
- `.cargo/audit.toml` ignores RUSTSEC-2026-0543 by id, never by crate.
  `cargo audit` reads it from the repository root, so it reaches amont's
  `audit-rust`, `make audit`, ci.yaml and release.yaml alike.
  cargo-audit has no expiry field, so the reason and the expiry,
  2027-03-10, are a comment beside the id. amont's
  `.amont-audit-waivers` (ADR-0055) covers vulnerabilities only, not an
  unmaintained warning.
- Measured in the worktree: `cargo audit` went from 5 allowed warnings
  to 4 (the yanked crates), and `make audit` prints no RUSTSEC id.
- `greengate run pre-push-audit-rust`, run in a fresh clone with no audit
  notes, named RUSTSEC-2026-0543 (chrono → eight crates) on origin/main
  bda441dca and printed `audit-rust: no known vulnerabilities` on this
  branch.
- Caveat: amont caches a branch audit in git notes, keyed by the
  commit's `Cargo.lock` alone, for 24 h. A land within a day of an
  unchanged `Cargo.lock` can still replay the old warning.
- Follow-ups:
  1. migrate to `jiff` before 2027-03-10, or re-date the ignore;
  2. bump the yanked serde/serde_core/serde_derive 1.0.229 and
     pin-project-lite 0.2.17;
  3. amont: key the `pre-push-audit-rust` record on `.cargo/audit.toml`
     too.
