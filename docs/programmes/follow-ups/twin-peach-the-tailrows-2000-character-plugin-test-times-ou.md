+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# the tailRows 2000-character plugin test times out under load

## Question

Filed from the answer of fleet-orchestrator's
[mighty-elder](../fleet-orchestrator/mighty-elder-a-drive-dry-run-says-held-on-the-primary-for-a-t.md) (greenlift PR #1875). On 2027-01-01,
in a full `make check` on a loaded Mac, the plugin test `tailRows lays out a
2000-character answer on one line whole, its last row ending with the last word`
went past its 5 s timeout and stopped the run. `make plugin` alone then passed
682 of 682. Find what makes it slow: the time of `tailRows` itself on 2000
characters, or only the host's load.

## Look at

- The test in `claude-plugin/tests/transcript.test.ts`, and `tailRows`.

## Answer looks like

- The measured time of the test alone and under load, and the cause.
- A fix that makes the work cheaper or keeps the test off the wall clock; a
  longer timeout alone only with the measurement that justifies it.
