+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# drive head functions print raw control characters

## Question

The drive's head functions in `crates/greenlift/src/cli/programme/drive/pass.rs`,
`under` and `headed_lines`, split a message on line breaks and prefix each line
with `greenlift: `, but they do not escape other control characters. A
`machine.toml` parse error quotes the file's own line, so an escape sequence in
that file could reach the terminal unescaped during a drive pass. The Rust and
Unix reviewers of greenlift PR #1904 raised it; it predates that change. Escape
the control characters of every head line, as `headed_lines` already does for the
note lines after a `\n` (PR #1874).

## Look at

- `crates/greenlift/src/cli/programme/drive/pass.rs`: `under` and `headed_lines`,
  and how the `\n` escaping of PR #1874 is applied to each note line.
- `crates/greenlift/src/cli/programme/host_place.rs`: the `tell_headed` calls that
  print a `machine.toml` parse error during a ticket launch (fixed in PR #1904).
- The binary test PR #1904 added for a hand `programme launch` with a broken
  `machine.toml`, as a model.

## Answer looks like

A binary test writes a `machine.toml` whose parse error quotes a line containing an
ESC byte (for example `\x1b[2J`), runs a drive pass or a hand `programme launch`,
and asserts stderr holds no raw control byte: each such byte is shown escaped and
every line still starts with `greenlift: `. The test fails before the fix and
passes after it.
