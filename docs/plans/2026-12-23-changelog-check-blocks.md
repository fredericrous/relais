---
status: done
branch: prog/follow-ups/f192-raise-changelog-check-to-block
repos: [relais]
adrs: []
ticket: relais:follow-ups/f192-raise-changelog-check-to-block
plan-id: p-01MAG8W8BVNW9FJZXK0P2YJTZ3
---
# Changelog check blocks

## Review panel

👉 **Decide:** none, the programme's approval covers this ticket.
📍 relais · 1 phase · next: Phase 1. Panel: backend (sonnet), codex.
**Changed by review:** verification proves a refused push; `greengate trust` after the manifest edit.
**Verdicts:** backend approve after patches; codex approve-with-changes, applied; 0 carried.

## Picture

```
git push ──> pre-push `changelog` ──> amont changelog check
                                        │ exit != 0
             before: warn, push goes on │
             after:  block, push refused┘
```

A failing `changelog` check now stops the push instead of printing a warning.

## Goal

A push to relais that edits `CHANGELOG.md` under `## Unreleased`, or carries a
malformed fragment, is refused instead of warned about. Every host that runs the
hook has an amont that knows the verb.

## Non-goals

The relais-actor image's pins, CI's jobs, and the fragment format.

## Code review
- relais: none — no reviewed file type

## Behaviour

The pre-push `changelog` line of `greengate.conf` is `block`. Hosts checked on
2026-12-23:

- the laptop: amont is `greengate 6.24.0`;
- the relais-actor image (homelab `scripts/substrate/relais-actor/Dockerfile`):
  `GREENGATE_VERSION=6.13.0`; it pushes only homelab branches;
- the Coder workspace pod: no amont and no greengate, so no hook runs;
- relais-primary pod: no amont, no push of this repository;
- CI runners: the release workflow pushes only the homebrew tap.

All are 6.3.1 or newer where the hook runs. The v0.114.0 Release run
concluded `success`.

## Phases

- [x] Phase 1 — raise the check and drop the warn-until comment:
  `greengate.conf`; regenerate `AGENTS.md` and `CLAUDE.md` with
  `greengate agents-md` if they change.
  The edit changes the manifest's bytes, so it needs `greengate trust` here
  before the commit. Trust is keyed on content and shared by every worktree,
  so one acceptance covers this laptop, the only host that runs the hook.

## Verification

- `amont changelog check` on the branch exits 0.
- `greengate list --json --stage pre-push` reports `changelog` with severity
  `block` (before this change: `warn`) and status `runs`, with no
  untrusted-manifest gap; `greengate trust --show` lists the new manifest.
- On a throwaway local branch, commit a line under `## Unreleased` and run
  `greengate rehearse --wait`: it exits non-zero and names `changelog` as a
  blocking failure. Nothing is pushed, and the branch is deleted.
- `greengate list --json --stage pre-push --pushed` on this branch reports
  `changelog` `inert`, since neither `CHANGELOG.md` nor `changes/` is touched.

## Decision log

- 2026-12-23 — a host with no greengate hook does not count as lagging,
  because the check cannot run there to fail.
- 2026-12-23 — `greengate agents-md` left no diff.

## Outcome

- `greengate trust` accepted the new manifest; `greengate list` reports
  `changelog` `block`, `runs`, with no untrusted-manifest gap; `greengate
  trust --show` says `trusted here`.
- `amont changelog check` on the branch: exit 0.
- Throwaway branch with a line under `## Unreleased`: `greengate rehearse
  --wait` exit 1, `pre-push-changelog` failed. Branch deleted, nothing pushed.
- A fragment holding a `##` heading: `greengate run changelog` exit 1.
- A fragment folded by `amont changelog collect 9.9.9` and committed, as a
  release does: `greengate run changelog` exit 0.
- The branch's own `--pushed` list: `changelog` `inert`.

## Implementation review

- implementation-review (opus): approve-with-changes; malformed and collect
  cases exercised, plan closed, wording fixed. 75k, 35 s.

## Full reviews (reference)

- backend, round 1: approve-with-changes (high: no entry proved refusal;
  medium: the land entry was vacuous). Round 2 and the final delta: approve.
  28k, 27k and 42k tokens; 52 s, 8 s, 27 s.
- codex: approve-with-changes (high: manifest trust is not renewed). Applied.

<!-- panel: repos=relais reviewers=backend,codex body-sha=547714ff72aa -->
