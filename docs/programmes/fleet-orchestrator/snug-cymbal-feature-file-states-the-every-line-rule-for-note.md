+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# feature file states the every-line rule for notes

## Question

Filed from the leftovers of [brave-hazel](brave-hazel-reap-stranded-take-and-reclaim-print-later-lines.md) (greenlift PR #1790, merged as 0aab993559); low, advisory in both its reviews.

`features/work-programme-tickets.md` states that every line of a note starts with its head only for map notes. Since brave-hazel, the reap, stranded pulls-cache, plan-holder and reclaim notes follow the same rule, each with its own head, and the feature file does not say so.

## Look at

- `features/work-programme-tickets.md`: the every-line rule for map notes.
- The Resolution of brave-hazel, which names each site's head.

## Answer looks like

The feature file states the rule once for every programme note, naming the heads (`greenlift: reap <slug>: `, `greenlift: stranded: <repo>: `, `greenlift: reclaim: `, `greenlift: `), and `relais programme check` still exits 0.

## Resolution

gist: the feature file states the every-line rule once, under Rules, with each note's head.

`features/work-programme-tickets.md` holds one rule naming `greenlift: reap <slug>: `, `greenlift: stranded: <repo>: `, `greenlift: reclaim: ` and `greenlift: `; the copy in the `programme list` outcome is gone. The rule names note kinds rather than every stderr line: the line `skipped_map` prints for a failed launches probe (`reap.rs`) is not split per line. `relais programme check` exits 0.
