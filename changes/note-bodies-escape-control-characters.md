The notes and errors `relais programme` commands print on stderr now show a
control character they quote, such as an ESC or a tab in a path or in git's
output, as its escape (`\u{1b}`, `\t`) instead of sending it to the terminal.
