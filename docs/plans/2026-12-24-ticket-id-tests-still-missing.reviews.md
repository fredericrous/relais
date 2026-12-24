# Full reviews: ticket id tests still missing

## Round 1 (sonnet)
Every finding was accepted.
- backend, approve-with-changes (57k, 96 s): helper is dead code on Windows; the
  mutants workflow runs the suite with no greengate; hook environment unstated;
  libtest hides the skip line.
- lang:rust, approve-with-changes (63k, 84 s): the same four, and the `classify`
  unit test also fails under the mutation.
- platform, approve-with-changes (53k, 51 s): mutants workflow, Windows, `HOME`;
  a leg skipped on a signature shows no test line.
- tui, approve-with-changes (23k, 28 s): skip line captured; failure message
  underspecified; signature-skipped legs.
- unix, approve-with-changes (53k, 73 s): which greengate the hooks run; a set
  `RELAIS_TEST_GREENGATE` must be final; skip line; signature-skipped legs.

The body grew past x1.25 because two high findings needed text: without the
mutants install that workflow breaks, and without the environment the test could
write the developer's trust store.

## Round 2 (sonnet)
- backend, approve-with-changes (28k, 39 s); tui, approve-with-changes (14k, 11 s);
  lang:rust (29k, 34 s), platform (25k, 45 s) and unix (18k, 15 s), approve.

Carried into implementation:
1. [medium] keep the CI install step unconditional, so a leg skipped on a
   signature still proves the download.
2. [low] dispatch `mutants.yaml` once on the branch.
3. [low] the skip line starts with `SKIPPED (missing dependency)`.

## Codex
Not run: usage limit until 2026-12-26 23:38.
