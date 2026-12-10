# Full reviews: Dated ticket records its before-count

All seats on sonnet; Codex on its default model at high effort.

## Round 1

- backend, approve-with-changes (26k, 32 s): #1 medium "before <due>" wrong for an overdue ticket (rejected, duplicate of tui#1); #2 medium verification rows not observable (accepted); #3 low greengate row not reproducible (merged into unix#2); #4 low fenced paths unseen (rejected: lang:rust#1 scans them).
- lang:rust, approve-with-changes (26k, 32 s): #1 medium scan fenced lines (accepted); #2 medium hitl dated tickets skipped by the afk filter (accepted); #3 medium CLI test row (duplicate of backend#2); #4 low past-due wording (duplicate of tui#1).
- tui, approve-with-changes (26k, 27 s): #1 high no tense in the message (accepted); #2 high a recorded count could not clear the warning: `Before-count:` (accepted); #3 low rows for both (accepted).
- unix, approve-with-changes (21k, 18 s): #1 medium CLI row (duplicate of backend#2); #2 low record the pre-change exit code first (accepted).

## Round 2

- backend, approve-with-changes (33k, 17 s): #5 medium Picture out of date; #6 medium bullet `- Before-count:`; #7 low feature Rule omits silencing; #8 low one test per path form. Carried into implementation.
- lang:rust, approve-with-changes (30k, 12 s): #5 medium one ticket per path form; #6 medium bullet form. Carried.
- tui, approve-with-changes (29k, 10 s): #4 medium bullet form. Carried.
- unix, approve (25k, 8 s): #3 low bullet form. Carried.

## Codex

- approve-with-changes: #1 high an empty or unfilled `Before-count:` silenced the warning (applied: the value must begin with a digit; a simpler grammar than its proposed date check); #2 medium carried corrections not in the body (carried).

## After Codex

- backend, approve (35k, 9 s): two low carried: the warnings fixture uses a filled line; the skill text says the line holds a number.
- lang:rust, approve (32k, 7 s): one low carried: the value is trimmed before the digit test.
