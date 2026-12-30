+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# driven_slugs prefixes every line of a load error

## Question

Filed from the leftovers of [jade-ermine](jade-ermine-the-stranded-pass-keeps-its-error-causes.md)
(PR #1645, low, a reviewer's reading of the code, not reproduced). `driven_slugs`
prints a `load_listed` error whole. A multi-line TOML error would leave its
continuation lines without the `greenlift:` prefix. Make every line of that
error carry the prefix, or show by a test that the error is always one line.

## Look at

- `crates/relais/src/cli/programme/drive/intake.rs`: `driven_slugs`, and where
  it prints a `load_listed` error.
- A TOML error with more than one line, from a malformed map or `machine.toml`.

## Answer looks like

A test feeds `driven_slugs` a load error that spans several lines and reads
stderr: every line starts with the `greenlift:` prefix. Or the test shows the
error is one line on every path, and the ticket says so.

## Resolution

gist: every line `driven_slugs` prints about a map it cannot read starts with `greenlift: <slug>: `, however many lines the error has.

A multi-line error is possible, though not from TOML: a malformed map is a
problem of the map with a one-line message, never a load error. Git's stderr and
a path with a newline in it do span lines. The load error, the listing's notes
and a failed listing now go through one helper, which also drops blank lines and
ends a line at a bare carriage return. The tests read the entries of
`driven_maps`, which `driven_slugs` prints one by one, and failed before the
change. Design, review and verification:
`docs/plans/2026-12-30-driven-maps-prefix-every-line.md`.
