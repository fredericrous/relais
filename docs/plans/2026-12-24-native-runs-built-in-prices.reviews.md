# Reviews of "Native runs use built-in prices"

Round 1 (sonnet), body e9f04b6426e0, 717 words.

- backend: approve-with-changes (57k, 72 s). 1 negative case not runnable:
  accepted. 2 no Phase 2 check: accepted. 3 no check for import or a
  never-observed alias: accepted. 4 fast-mode reason for a built-in model:
  rejected, the plugin parses that sentence and it names the remedy. 5
  doctor's all-clear wording: accepted.
- lang:rust: approve-with-changes (66k, 94 s). 1 doctor reads the settings
  itself: accepted. 2 census test: accepted. 3 replacement for the empty-table
  test: accepted. 4 combined label: accepted.
- tui: approve-with-changes (36k, 25 s). 1 unit and version hint in the
  refusal: accepted, shorter. 2 all-clear wording: accepted.
- unix: approve-with-changes (70k, 77 s). 1 (high) bare slug makes `rearm`
  exit 2: accepted. 2 close f296: rejected here, a ticket session touches no
  other ticket; it goes in the report.

Round 2 (sonnet), body f484b628cefa, 857 words.

- backend: approve-with-changes (33k, 27 s). Low, carried: the Phase 2 check
  should also see each released ticket's next run pass the preflight.
- lang:rust: approve-with-changes (40k, 46 s). Medium, carried: a doctor unit
  test through `PricingConfig::of` with no `[pricing]` table.
- tui: approve (19k, 14 s). unix: approve (23k, 15 s).

Codex: not run (optional step).
