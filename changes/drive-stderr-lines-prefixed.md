---
type: fix
---
Every line `greenlift programme drive` writes to stderr under a `greenlift: ` head now carries that head, also when the message holds newlines, as git's stderr or a path with a newline does.
