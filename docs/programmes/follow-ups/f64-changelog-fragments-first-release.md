+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
due = "2026-12-16"
+++
# Measure changelog fragments on the first relais release

## Question

t18 shipped `amont changelog new|collect|check` (amont 6.3.1) and a `warn` pre-push `changelog` check in `greengate.conf`. Did the first relais drive and release after it go as planned, and is `check` ready to block?

## Look at

- `docs/programmes/drive-only/t18-changelog-fragments.md` (Resolution), amont `docs/plans/2026-12-01-changelog-fragments-per-pr.md` (Outcome).
- `amont --version` on every host that pushes to relais.
- The release PR and the release workflow's `## vX` check.

## Answer looks like

Conflicts on `CHANGELOG.md` or `changes/` over the drive (target 0), and whether a `collect` release passed the workflow. If both hold and every pushing host has amont 6.3.1, raise the `changelog` check in `greengate.conf` from `warn` to `block`. If a fragment PR conflicted or `collect` failed the check, revert the check and the `tag-release` step 0b.

## Resolution

gist: two collect releases passed the workflow (v0.114.0 unobserved), 0 conflicts; the check stays `warn` until the other hosts' amont is confirmed.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/f64-changelog-fragments-first-release.md

Measured 2026-12-16 from origin/main since 2026-12-02:

- **Conflicts on `CHANGELOG.md` or `changes/`: 0.** The only merge commit that touched `changes/` (3266fbc6f) conflicted on `drive.rs` alone.
- **`collect` releases:** v0.112.0, v0.113.0 and v0.114.0 each fold the fragments into `## vX` and delete them (339f13dec for v0.114.0). The release workflow succeeded for v0.112.0 and v0.113.0; v0.114.0's run was queued and not observed.
- **Hosts:** `amont --version` on this host prints `greengate 6.17.0` (amont is served by greengate), past 6.3.1. Other hosts that push to relais cannot be read from here, so `changelog` in `greengate.conf` stays `warn`; no revert is needed. [f192](f192-raise-changelog-check-to-block.md) tracks the raise. Raise it to `block` once each pushing host's `amont --version` is confirmed at 6.3.1 or newer.
