# Full reviews

- backend (sonnet): approve-with-changes, then approve twice. Acceptance cannot verify the installed build (high), vacuous test (medium), yield as a count (medium); all fixed. 41k, 27k, 25k tokens; 40 s, 24 s, 27 s.
- lang:rust (sonnet): approve-with-changes twice. Test specification (high), acceptance scope (high), then test could delete `/private/tmp` entries (blocking); all fixed. 41k, 32k tokens; 41 s, 27 s.
- tui (sonnet): approve-with-changes, then approve. Below-target note (medium, rejected), cost in size (low, fixed). 39k, 18k tokens.
- unix (sonnet): approve-with-changes, then approve. Acceptance (high), test (medium), help text (low); all fixed. 34k, 17k tokens.
- codex: approve, no new finding (run in a read-only sandbox).
