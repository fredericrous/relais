# Watcher resumes a dead driver: full reviews

## Full reviews (reference)

Round 1 (sonnet, all approve-with-changes): architect 23k/26 s, po 18k/20 s, tui 18k/18 s, unix 19k/24 s, backend 23k/33 s, lang:rust 25k/35 s. Round 2 (resumed): backend 28k/10 s, architect 31k/13 s, lang:rust 33k/12 s, po 26k/11 s, tui 26k/12 s, unix 27k/14 s, all approve-with-changes.

Round-1 dispositions: architect #1 #2 #4 accepted, #3 rejected (a driver row exists only while a held work claim of its programme names it, `watch::sessions`), #5 rejected (the proof installs into a scratch state dir on purpose). po #1 #2 #3 accepted (#2 as a plain marker file), #4 to a follow-up at close (growth cap), #5 rejected. tui #1–#7 accepted. unix #1–#7 accepted (#5 merged with architect #4). backend #1–#5 accepted, #6 #7 no edit. lang:rust #1–#5 accepted, #6 no edit.

Carried into implementation (round 2): the Phase 1 `waiting` check asserts a stderr line and no new `actions.log` line (backend, lang:rust, po, tui, unix); the `--all` text row puts the slug FIRST (tui; "sixth field" counts fields, the slug is column 1); `gave up` asserted once across two ticks (tui); `--json` `programme` only under `--all` tested (lang:rust); `freed` logged once per slug with one `end_session` (lang:rust); a spawn `failed` line names `claude --resume <uuid>` (tui); `waiting` is the one stderr line a job may write while a dead driver waits (architect, unix); bootout exit 113 pinned in a test (lang:rust); a `--resume` rollback threshold and the SIGTERM gap filed as follow-ups (po); stamps and `resumes/*` pruning tested (backend).
