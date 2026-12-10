---
status: done
branch: prog/follow-ups/f53-chrono-rustsec-audit
repos: [relais]
ticket: relais:follow-ups/f53-chrono-rustsec-audit
plan-id: p-01M9FP1EKT91J4AACM8CG17YCP
---
# The chrono unmaintained advisory gets a dated ignore

## Review panel

👉 **Decide:** none — approve if a dated, by-id ignore is acceptable while chrono has no maintained release.
📍 relais · 1 phase · next: Phase 1. Panel: backend (sonnet-5-5), ⚠ codex: usage limit.
**Changed by review:** a Verification check that can fail; the expiry's follow-up ticket named; the picture's wording.
**Verdicts:** round 1 approve-with-changes, round 2 approve; 0 carried; words 565 → 628 (×1.11); remove 0, merge 0.

## Picture

```
cargo audit (repo root) --reads--> .cargo/audit.toml
                                    ignore RUSTSEC-2026-0543 to 2027-03-10
      |
      +--> amont audit-rust (land)   \
      +--> make audit / ci.yaml       > none names chrono any more
      +--> release.yaml audit        /
```

The picture shows one config file read by each gate's own `cargo audit`
run (amont, `make audit`, release.yaml), all from the repository root, so
one ignore quiets all of them.

## Context

Every land, every CI `audit` job and every release prints
RUSTSEC-2026-0543 against chrono 0.4.45. The advisory is
`informational = "unmaintained"` and has `patched = []`: "all versions
are affected", so no chrono bump clears it. It recommends moving to
`jiff` or `time`.

relais's eight crates make 238 `chrono::` calls in 92 files: `Utc::now`,
RFC 3339 parse and format, `NaiveDate`, `Duration` and a few
`FixedOffset`/`Local` uses. All of them handle timestamps. Moving off
chrono is a migration across every crate, sized for a programme, not for
this ticket.

The warning reaches the land through amont's `audit-rust`, which runs
`cargo audit` in the repository root and names each advisory id that
`cargo audit` prints. amont's dated waiver file (`.amont-audit-waivers`,
ADR-0055) covers vulnerabilities only. An unmaintained warning never
consults it, so it is the wrong tool here. `cargo audit` reads
`.cargo/audit.toml` from the working directory, so an ignore there
reaches the land, `make audit`, CI's `audit` job and the release job
alike.

## Phases

- Phase 1 — `.cargo/audit.toml` and
  `docs/programmes/follow-ups/f53-chrono-rustsec-audit.md`: the ignore
  and the ticket's closure, as below.

## Change

1. Add `.cargo/audit.toml` with `[advisories] ignore = ["RUSTSEC-2026-0543"]`.
   - The ignore is by id, never by crate. A future chrono vulnerability
     still surfaces under its own id.
   - cargo-audit's ignore has no expiry field. A comment above the id
     states the reason and an expiry of **2027-03-10**, 90 days out,
     matching amont's waiver ceiling.
   - The comment names the way out: move to `jiff` (or `time`) and delete
     the ignore.
   - No date-based test: a check that turns CI red on a calendar date
     would block unrelated work.
2. Close the ticket with its Resolution (`status = "closed"`, a `gist:`
   line). No map file is edited.

The yanked `serde`/`serde_core`/`serde_derive` 1.0.229 and
`pin-project-lite` 0.2.17 also warn on every land. They are a lockfile
bump, out of this ticket's scope, and are reported as a follow-up.

## Verification

- `cargo audit` in the worktree no longer names RUSTSEC-2026-0543.
  Before: 5 allowed warnings. After: 4, the yanked crates.
- `greengate run pre-push-audit-rust` names no chrono advisory in a
  clone that has no `refs/notes` audit records. greengate caches a
  branch-mode audit in git notes, keyed by the commit's `Cargo.lock` blob
  alone (`inputs_of`), for `greengate.auditMaxAge` (24 h). In the live
  checkout, a land replays the old warning until that record ages out.
  That is an amont defect, reported as a follow-up.
  Actual: in a clone with no audit notes, origin/main bda441dca named
  RUSTSEC-2026-0543. 1d58a0178 printed `audit-rust: no known
  vulnerabilities`.
- `make audit 2>&1 | grep -Ec 'RUSTSEC-[0-9]{4}-[0-9]{4}'` prints 0
  (before: at least 1). So ci.yaml's `audit` job (ci.yaml:279) emits no
  `::warning::` annotation on this PR, and release.yaml's audit step
  (L317-320) takes its "no advisories against the locked tree" branch
  (`cargo audit` exits 0, no id in the log).
  Actual: 0. `cargo audit` reports 4 allowed warnings (the yanked crates),
  down from 5.

## Follow-ups (reported, not filed here)

- Migrate the eight crates from chrono to `jiff` before 2027-03-10, then
  delete the ignore. Recheck the advisory on that date. The driver files
  this as a follow-ups ticket carrying the 2027-03-10 date, the only place
  the expiry is tracked outside the TOML comment.
- Bump the yanked serde trio and pin-project-lite in `Cargo.lock`.
- amont: the `pre-push-audit-rust` record key should include
  `.cargo/audit.toml`, so a changed ignore list is not masked by a cached
  verdict.

## Non-goals

- No chrono migration, no lockfile bump, no amont change.

## Code review

- relais: none — no reviewed file type (a TOML config and markdown)

## Full reviews (reference)

- backend, round 1 (sonnet-5-5, 26k tokens, 27 s): approve-with-changes.
  1. [medium] `make audit` cannot fail on findings, so "passes as before"
     proved nothing. Measure the RUSTSEC id count instead. Accepted.
  2. [low] The expiry has no enforcement. Name the follow-up ticket that
     carries the date. Accepted.
  3. [low] The picture said one `cargo audit`. Each gate runs its own.
     Accepted.
- backend, round 2 (sonnet-5-5, 28k tokens, 8 s): approve. All three
  resolved, none new.
- codex: not run. Usage limit hit (exit 1); a relaunch would hit the same
  limit.

<!-- panel: repos=relais reviewers=backend body-sha=e9dffa634b01 -->
