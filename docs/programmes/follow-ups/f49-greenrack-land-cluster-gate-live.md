+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenrack"]
due = "2026-12-23"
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

## Progress

2026-12-09, still open, `due` moved from 2026-12-02 to 2026-12-23. The
release is out, but no qualifying land has happened yet:

- The release is installed. `/usr/local/bin/greengate` is 6.10.0, and the
  f35 fix is in greengate v6.1.1 (CHANGELOG: "cluster gate goes detached
  (relais follow-up f35)"). greenrack's hooks run that binary, and
  `greengate.rehearse.cluster` is `true` there.
- No greenrack land on this Mac owed `pre-push-registry`. The three land
  receipts in `greenrack/.git/greengate/land/` (2026-11-23, 11-24, 11-28)
  are all `landed`. They owed only `pre-push-audit-js` and
  `pre-push-audit-rust`.
- `.git/greengate/cluster.log` was last written on 2026-11-25. Its
  `pre-push-registry` lines are pre-fix detached-Workflow failures:
  `fetch exit 1`, failed snapshot pushes, and "the Workflow never appeared".
- greenrack's 2026-12-04 merges (#263 to #267) changed registry inputs
  (`*.ts`, `*.tsx`, `*.md`), but none of them left a land receipt or a
  `cluster.log` line here. They were not pushed through `greengate land` on
  this Mac, so they cannot answer the question.

Recipe for the session that picks this up: list the receipts with
`ls -t ~/Developer/Perso/greenrack/.git/greengate/land/`. Read
`.gates.owed` and `.gates.prestage` with `jq`. Take a receipt whose `owed`
includes `pre-push-registry`, then check its window in `cluster.log` for a
Job and for no `submitted greengate-rh-` line. Grep its log for
`evidence-missing`.
