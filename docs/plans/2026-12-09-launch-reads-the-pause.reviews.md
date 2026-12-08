# Full reviews: A paused programme starts no session

## Round 1 (all sonnet)
- backend: approve-with-changes (19k, 17 s). 1 medium: test the two ordering cases (not-open ticket, kill switch) — accepted. 2 medium: piloted check input/expected — accepted. 3 low merge: fold Phase 2 into Phase 1 — accepted. 4 low: drive pass double release is harmless — accepted.
- lang:rust: approve-with-changes (26k, 26 s). 1 medium: `release_claim` matches on session id, any kind — accepted (wording). 2 medium: destructure `paused`, helper before `state`/`store` move — accepted. 3 low: untested failed-release path — rejected (existing `release_claim` behaviour; a forced lock failure costs more than it protects). 4 low: fake marker — accepted.
- tui: approve-with-changes (17k, 17 s). 1 high: print the paused line before `release_claim` — accepted. 2 medium: a next action on line 2 — accepted. 3 medium: full driver id — accepted. 4 low: no ANSI — accepted. 5 low: 80 columns — rejected (reason already on line 1).
- unix: approve-with-changes (17k, 17 s). 1 medium: first stderr line byte-equal to `claim`'s — accepted. 2 medium: a SPEC launch exit list — rejected (none exists). 3 low: SIGINT note — accepted. 4 low: EPIPE-safe writes — rejected (every command uses `eprintln`).

## Round 2 (all sonnet)
- backend: approve-with-changes (22k, 15 s). All four resolved. Carried: the release-warning order wording (low), a docs grep check (low).
- lang:rust: approve (21k, 13 s). Carried: cite the release command's `Absent` exit 0 (low).
- tui: approve-with-changes (17k, 9 s). Carried: the release-warning order wording (medium), assert substrings (low).
- unix: approve (19k, 12 s).

## Codex (gpt-6-astra, high)
- approve-with-changes. 1 medium (a wrong statement): the repo skill has no driver-session exit list any more; the tick drives — applied, the edit goes in the "Drive a programme" by-hand `claim` then `launch` bullet. 2 medium (a wrong statement): SPEC's kill-switch paragraph promises exit 3 whenever the stop file exists — applied, a held pause takes precedence.

## Delta after Codex (all sonnet)
- backend: approve-with-changes (24k, 15 s). Carried: a Verification check of the SPEC kill-switch sentence (medium); a check-order line in the Picture (low).
- lang:rust: approve (19k, 13 s).
- tui: approve-with-changes (16k, 13 s). Carried: name both lines around the release warning (medium).
- unix: approve-with-changes (18k, 16 s). Carried: name the skill bullet by its text (low). Rejected: "no kill-switch paragraph in SPEC" — it exists, `docs/SPEC.md:1236` ("Kill switch and graded daily budget").
