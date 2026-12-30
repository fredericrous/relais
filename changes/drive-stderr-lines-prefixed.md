---
type: fix
---
Lines the passes of `greenlift programme drive` write to stderr under a `greenlift: ` head now carry that head on every line, also when the message holds newlines, as git's stderr or a path with a newline does.
