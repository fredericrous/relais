+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# the plugin lease-fence reports the errors it swallows

## Question

From jade-grouse (greenlift PR #1634): the plugin's fence in `lease-fence.ts` swallows errors without saying anything, in its default branch and its catch blocks. Make each say what failed.

## Look at

- jade-grouse's Resolution and plan `docs/plans/2026-12-29-lapsed-lease-takeover.md`.

## Answer looks like

The change lands with a test or check that fails without it.

## Resolution

gist: every lease-fence check that fails and lets the call run now logs one line with its cause; what runs and what is denied is unchanged.

- **The line** (`claude-plugin/hooks/lease-fence.ts`): `greenlift · lease not checked:
  <cause>; the tool call runs, the next one asks again`, for any other exit (with the
  command's own stderr line), a command that did not run or timed out, a session with no
  known directory, and an environment or clock that could not be read. A toast that
  throws on exit 28 logs the warning it could not show.
- **Where and how often**: `$.ui.log`, the transcript and the debug log, not sent to the
  model; once per session per 30 minutes for each kind of cause. The throttle never
  holds back a check or a denial.
- Verified: the plugin suite (675 tests). With the old `lease-fence.ts`, the 12 new tests
  that expect a line fail; without the `register.ts` wiring, the real-`$` test fails.
  Piloted: a `claude -p` session with no `greenlift` on PATH logged the line once over
  two tool calls, and both ran.
- Plan: `docs/plans/2026-12-30-lease-fence-says-its-errors.md`.
- Decided: a transcript line rather than a toast, which is gone in 4 s
  (decided-by: agent (ADR-0080)).
