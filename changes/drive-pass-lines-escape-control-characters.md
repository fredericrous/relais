The `greenlift: ` notes and warnings the drive pass prints on stderr, and the
map name that heads them, now show a control character they quote, such as an
ESC or a tab, as its escape (`\u{1b}`, `\t`). The `drive failed` and `skipped`
lines and the pass's stdout are unchanged.
