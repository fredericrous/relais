+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# headless reap and stranded prints escape control characters

## Question

Filed from the leftovers of [inland-nest](inland-nest-a-head-holding-a-newline-splits-a-headed-note-li.md) (greenlift PR #1835, merged as e514068cf1).

inland-nest made `headed_lines` escape the control characters of its head, through `holders::escaped`. Other `greenlift: reap <slug>` and `greenlift: stranded: <repo>` prints do not go through `headed_lines` and still print the raw slug or repository name, which a directory name can fill with a line break or an ESC. Escape control characters in those prints too.

## Look at

- `crates/greenlift/src/cli/programme/reap.rs`, around lines 122, 127, 375 and 545 (as of e514068cf1).
- `crates/greenlift/src/cli/programme/stranded/repository.rs`, around lines 185, 318 and 482.
- `holders::escaped` and `headed_lines` in `crates/greenlift/src/cli/programme/check.rs`.

## Answer looks like

Each of those prints writes the slug or repository name through the same escape; a test passes a name holding `\n`, `\r` and ESC and finds each printed line whole, with the control characters escaped.

## Resolution

gist: reap and stranded stderr lines spell out the control characters of the repository, branch and slug names they print

Done on branch `prog/fleet-orchestrator/chalky-lodge-headless-reap-and-stranded-prints-escape-control`, plan `docs/plans/2027-01-01-reap-stranded-escape-names.md`.
Every `greenlift: stranded:` line that names a repository, branch or slug is escaped whole (a pulls-cache note keeps its escaped head, and the lock line holds no such name); the `reap` prints that did not go through `headed_lines` escape the slug or directory; a `next:` command that escaping changed ends with `# escaped, not runnable as pasted`.
A test runs a dry run over a repository named with `\n`, `\r` and ESC; it fails on the old code.
Note bodies stay with [nutmeg-bison](nutmeg-bison-note-bodies-escape-control-characters.md).
