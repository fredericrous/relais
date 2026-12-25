# Reviews: show event runs in slots

## Round 1 (sonnet)

- backend, approve-with-changes (68k tokens, 87 s): a hung `ps` freezes the row, own thread; state the per-map limits; the drain test must require progress and wait for exits; the pilot needs a live run. All applied.
- lang:rust, approve-with-changes (82k, 119 s): own thread and receiver; order is per map; assert yellow and stale; name `programme.rs`. All applied.
- tui, approve-with-changes (43k, 31 s): own thread; shorter unreadable text, path on stderr with `--once`; headroom can differ by environment. All applied.
- unix, approve-with-changes (53k, 50 s): `--once` warns on stderr; an unlistable `drive` directory is unknown, not 0; 40 columns. All applied.

## Round 2 (sonnet)

- backend, approve (21k, 17 s). Carried: the 40-column claim holds for one-digit numbers only.
- lang:rust, approve-with-changes (20k, 15 s). Carried: a binary test where `drive` is a regular file.
- tui, approve (28k, 28 s). Carried: a wider row drops `running` so the unreadable count is never cut.
- unix, approve (16k, 11 s). No finding.

Codex was not run: another plan of the same day records its usage limit until 2026-12-26.
