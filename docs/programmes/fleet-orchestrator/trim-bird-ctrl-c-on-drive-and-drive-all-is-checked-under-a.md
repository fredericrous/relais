+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Ctrl-C on drive and drive --all is checked under a real terminal

## Question

A real Ctrl-C may signal git in the foreground process group as well as the
drive process, while the tests may signal only the drive process. Run
`relais programme drive <slug>` and `relais programme drive --all` under a
pseudo-terminal (the tty delivers SIGINT to the whole foreground group, as a
keypress does), send one Ctrl-C (byte 0x03) during a pass, and check that the
pass stops and that no git process from it survives. Record the result here.

## Look at

- The signal handling in the drive path (`drive/intake.rs` and its callers).
- The existing signal tests in `crates/greenlift/tests/programme_drive.rs`,
  which signal the drive process only.

## Answer looks like

For each of `drive <slug>` and `drive --all`, a pty run that shows the pass
ended as `skipped: interrupted` (or the interrupted line) and no leftover git
child, with the transcript or the command output quoted in the Resolution.

Note from hollow-grape (PR #1689): its test signals the drive alone during the
up-front fetch. Under the terminal, also check that the "fetch stopped; lock
left" line still appears and `fetch failed` does not, since git gets the
Ctrl-C too.
