# Full reviews: A resumed session's spend counts against the budget

## Round 1 (all sonnet)

- backend: approve-with-changes (19k, 23 s). 1 high resume group gets no median (accepted); 2 first_at type (accepted); 3 yesterday-resume over-count (accepted as a limit); 4 merge phases (accepted); 5 per-tick count line (rejected: a line every 60 s grows launchd.err).
- tui: approve-with-changes (15k, 13 s). 1 broken-stamp stderr line (accepted); 2 not-imported line names the group (accepted); 3 missing dir silent (accepted); 4 piloted checks the printed figure (accepted).
- lang:rust: approve-with-changes (25k, 26 s). 1 high resumed sessions must be imported (accepted); 2 invalid first_at (accepted); 3 `.364Z` and empty-list ledger tests (accepted); 4 real resume id (accepted, t21's live proof); 5 submodule (accepted).
- unix: approve-with-changes (15k, 15 s). 1 missing dir (accepted); 2 dotfile, lock, non-UTF-8 skip (accepted); 3 ENOENT absent (accepted); 4 stderr line (accepted); 5 first_at offset (rejected: an i64 unix time has none).

## Round 2

- backend: approve (26k, 10 s). Carried: a test asserting the bound string from a known first_at; a broken stamp repeats its line each tick, as a launch record does.
- tui: approve (20k, 8 s). Carried: no rows (silent) and import error (prints) are different cases.
- lang:rust: approve-with-changes (32k, 12 s). Carried: `read_stamp` drops the cause, so `resumed.rs` reads and parses the file itself, sharing only the `Stamp` type; resume rows keep `known: true`.
- unix: approve-with-changes (20k, 10 s). Carried: the not-imported line repeats every tick; it prints only on an import error.

## Codex (high effort)

approve-with-changes. 1 high: an import failure must keep ledger spend already recorded, mark the total incomplete (applied). 2 medium: leave resume rows out of the median samples (carried). 3 medium: the piloted check runs `tick_budget` before `start` (carried).

## Backend on the Codex edit

approve-with-changes (29k, 9 s): resolved. Carried: the two Codex mediums; "no spend" means a successful import with no rows, which stays complete.
