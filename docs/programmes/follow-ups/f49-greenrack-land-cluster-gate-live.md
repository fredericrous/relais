+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenrack"]
due = "2026-12-02"
+++
# A greenrack land with a cluster gate lands green

## Question

f35 fixed land's pre-stage handing a `cluster` gate to a detached Workflow
(greengate #561, merged 2026-11-28, unreleased then). Once a greengate
release that carries it is installed on this Mac, does a real greenrack
land that owes `pre-push-registry`, with `greengate.rehearse.cluster true`,
land with no `evidence-missing`?

## Look at

- `greengate --version` against the greengate CHANGELOG section that names
  f35. Is the installed version at or past it?
- greenrack's next land that touches the registry inputs. The land
  receipt's `gates.prestage`, the pre-stage's output, and
  `.git/greengate/cluster.log`.

## Answer looks like

One greenrack land receipt with `status: landed` that owed
`pre-push-registry`. Its pre-stage ran the gate on the Job lane (a Job was
created, no `submitted greengate-rh-` line), and no `evidence-missing`
appears. If the release is not out yet by the due date, move `due` and say
so.
