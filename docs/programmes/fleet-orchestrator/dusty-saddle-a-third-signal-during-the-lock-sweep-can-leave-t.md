+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a third signal during the lock sweep can leave the lock

## Question


A third signal during the board-fetch lock sweep ends the process and can leave the lock behind. The sweep should say on stderr that it is running, and `--quiet` must not hide its warnings. Source: leftover of spicy-jar (greenlift PR #1887).

## Look at
- greenlift `crates/greenlift/src/cli/programme/stranded/repository.rs`: the sweep and its signal handling.
- The `--quiet` handling of the stranded output.

## Answer looks like
A test shows that a third signal during the sweep leaves no lock the next fetch trips on. The sweep prints its running line, and a warning still prints under `--quiet`, each with a test.
