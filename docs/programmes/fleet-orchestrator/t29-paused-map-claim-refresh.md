+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A pause does not cut off a session already on its ticket

## Question

The `pause` key refuses a claim, and that includes the refresh a session
makes at each commit on a ticket it already holds. The prose pauses it
replaced stopped new starts only. Should a refresh of a live claim by its
own holder pass on a paused map?

Recommendation: yes. A pause stops new work; a session already running
finishes its ticket and keeps its claim.

## Look at

The `pause` resolver (t13) and `relais programme claim`;
`t16-move-the-follow-ups-pauses.md` § Resolution.

## Answer looks like

On a paused map the holder's refresh exits 0 and every other claim is still
refused, with a test for each, or the Resolution says why the refusal stays.
