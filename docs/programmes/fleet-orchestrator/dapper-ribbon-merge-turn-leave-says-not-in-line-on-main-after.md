+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# merge_turn leave says not in line on main after a merged PR

## Question


After greenlift PR #1887 merged (merge commit 71950f80b5, judged head 1a2330878e), `merge_turn.py leave` reported "not in line on main". The merge itself reads MERGED at the judged head. Find why `leave` reads the merge as not in line, and fix it or record why the report is harmless. Source: leftover of spicy-jar.

## Look at
- relais `merge_turn.py` `leave` and its in-line check.
- The turn state of greenharness/greenlift PR #1887.

## Answer looks like
A `merge_turn.py leave` after a merge reports in line, with a test; or the Resolution names the cause and why the report is harmless.

## Resolution

gist: the report is `leave`'s success message, so it is harmless and no code changes

The report is harmless: `left: #1887 is not in line on main` is what
`merge_turn.py leave` prints when it succeeds. It states the result of
leaving, not a check of the merge.

- `leave()` in `merge_turn.py` prints that line and exits 0 both when it has
  just removed the PR's entry and when there was none. The command's other
  stdout endings are exit 10 (another worktree's live entry) and exit 75 (ref
  busy); errors exit 1 on stderr. It never reads the PR or its merge commit.
- The script is not relais code. It belongs to the `merge-when-green` skill:
  `parts/gate/skills/merge-when-green/merge_turn.py` in greenharness/skills
  (the installed copy is identical to its `origin/main`).
- The spicy-jar session's transcript holds the exact line, printed at
  2027-01-01T08:26:47Z, 13 s after PR #1887 merged at 08:26:34Z. It read the
  line as a failure.
- `refs/merge-turn/main` on greenharness/greenlift held an empty line when
  read at 19:06Z the same day.
- The exit status is already tested: `python3 -m unittest
  tests.test_merge_turn` passes in greenharness/skills, including `leave`
  exiting 0 for a present and an absent entry. The message text is not
  asserted.
