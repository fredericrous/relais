---
status: done
branch: prog/follow-ups/f86-rearm-json-and-dry-run
repos: [relais]
ticket: relais:follow-ups/f86-rearm-json-and-dry-run
plan-id: p-01M9KRB0TTNQNT82B74G7XNV04
---
# rearm --json prints one shape, --dry-run takes no lock

## Review panel

👉 **Decide:** none — approve if one envelope and a lock-free dry run resolve f86.
📍 relais · 1 phase · 1 PR · next: Phase 1. Panel: backend, rust, unix, tui, architect, po (sonnet).
**Changed by review:** envelope contract stated (no shim, exit code, empty arrays); lock only in `Mode::Apply`; Verification gives expected values.
**Verdicts:** round 1 six approve-with-changes; round 2 backend approve-with-changes; 4 low/medium carried (error-path and empty-case tests, checksum, `reason` wording); words 220 → 365.

## Non-goals

No change to the text output of `rearm`, other than the stale-list stderr line of `--dry-run`.

## Goal

`relais programme rearm --json` prints one documented envelope for the
re-armed events and the skipped programmes, and `--dry-run` reads without
taking the drive lock, so it never waits on a live pass.

## Phases

1. In `crates/relais/src/cli/programme/rearm.rs` and `crates/relais/tests/programme_drive.rs`:
   `--json` prints one envelope (replacing the array shipped in t36, #862; no in-repo consumer reads it, so no shim):
   `{"dry_run": bool, "programmes": [{"programme", "rearmed": [{"event", "ticket"}]}], "skipped": [{"programme", "reason"}]}`.
   `programmes` lists only programmes with re-armed events (as the text summary counts them); with none, the envelope prints with empty arrays. `reason` is `busy` (the only stable value) or the error text; `dry_run` moves from each programme to the root. The exit code is unchanged: non-zero when `skipped` is non-empty, the envelope printed either way.
   `--dry-run` reads `events.json` without the lock: `rearm_one` takes the lock only in `Mode::Apply`, so the `busy` arm is reachable only there; `Store::write` renames atomically, so a read sees a whole file. An unreadable file still lands in `skipped` with the error text. In text mode a dry run adds one fixed stderr line saying the list may be stale while a pass runs; `--json` carries `dry_run: true` as that marker. The module and `rearm_one` doc comments are updated.
   Tests: the envelope parsed for a run that re-arms and for a run that skips a locked programme (exit non-zero, `reason` is `busy`); a dry run with the lock held exits 0, lists the event and leaves `events.json` unchanged.

## Verification

- `cargo test -p relais --test programme_drive rearm`: one given-up event; `rearm --json` gives `dry_run:false`, one `programmes[0].rearmed` entry and `skipped:[]`; with the lock held and no `--dry-run`, `skipped[0].reason=="busy"` and a non-zero exit; with the lock held and `--dry-run`, exit 0 and the event listed.
- Piloted: `relais programme rearm --all --dry-run --json` on a state dir with a given-up event prints one JSON object with exactly the keys `dry_run`, `programmes`, `skipped`, a non-empty `programmes`, and `events.json` is unchanged.

## Code review
- relais: backend, lang:rust, unix (no screen change; no new module boundary)

## Full reviews (reference)

### Outcome

- `cargo test -p relais --test programme_drive`: pass. With the lock held, a dry run exits 0, lists the event and leaves `events.json` byte-identical; a real run exits non-zero with `skipped[0].reason == "busy"`; no match gives empty arrays; an applied run resets `attempts` to 0.
- Not tested: an unreadable `events.json` landing in `skipped` (the unchanged `Err` arm).

### Implementation review

- implementation-review: approve-with-changes; 2 low `deliberate:` (applied-run `skipped` assert is covered by the empty and dry runs; `env` name kept short in a test scope). Feature delta left to f87.
- backend: approve; 3 low deliberate (no consumer outside docs, no tag has the command, `Store::write` renames atomically).
- lang:rust: approve-with-changes; 5 low/medium `deliberate:` (no consumer; `reason` documented as `busy` or text; Option kept; `total` is trivial; one test kept for its shared setup).
- unix: approve; 1 low deliberate (shape replaced before any release tag).

<!-- panel: repos=relais reviewers=backend,lang:rust,unix,tui,architect,po body-sha=94f7b98c863e -->
