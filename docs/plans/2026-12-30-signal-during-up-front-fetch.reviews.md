# Reviews: signal during up-front fetch

Round 1 (sonnet), body 679d089d8f4f:

- backend, approve-with-changes (45k, 40 s): 1 [medium] add the `unix`
  code-review profile; 2 [low] the fetch glob goes in `held_on`'s `own`, not
  its `pattern`; 3 [low] drop the whole-suite verification entry. All applied.
- lang:rust, approve-with-changes (42k, 42 s): 1 [low] same as backend 2.
- tui, approve (41k, 27 s): 1 [low] same as backend 2.
- unix, approve-with-changes (30k, 27 s): 1 [medium] assert the expected lines
  on stderr alone. Applied.

Round 2 (sonnet), body 135e19c18788: backend, lang:rust, tui and unix approve,
every finding resolved.

Codex (gpt-6-astra), approve-with-changes: 1 [medium] also require the exit
within 10 s of the drive's start, so a signal sent over 5 s into the fetch
cannot let the 10 s backstop pass for it. Not taken: that limit would count the
drive's start-up, which a loaded host stretches, and so fail a correct drive;
the false pass needs a regression and a test process stalled for 5 s at once.
