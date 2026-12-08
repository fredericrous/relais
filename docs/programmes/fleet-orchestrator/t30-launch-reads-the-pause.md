+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A paused programme starts no session

## Question

`relais programme launch` does not read the `pause` key, so a driver that
claimed a ticket before the pause can still start its session. Should
`launch` refuse on a paused map?

Recommendation: yes, with the same exit and `is paused:` line as `claim`. A
pause stops new work; running sessions are left alone.

## Look at

`relais programme launch`, the `pause` resolver (t13),
`t29-paused-map-claim-refresh.md` § Resolution.

## Answer looks like

On a paused map `launch` starts nothing and says why, with a test, and the
claim is not left held by a session that never started; or the Resolution
says why a launch should pass.
