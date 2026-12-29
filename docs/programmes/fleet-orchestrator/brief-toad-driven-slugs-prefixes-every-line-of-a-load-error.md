+++
type = "task"
mode = "afk"
status = "open"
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
