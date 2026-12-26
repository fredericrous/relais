+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A signal during a claim says the tick is waiting

## Question

Filed from [t70](t70-signalled-tick-leaves-at-once.md)'s final answer (PR #1403), a reviewer's suggestion left unfixed. A signal to the tick during `claim`, `launch` or `release` waits for that step, up to its 300 s wall, and prints nothing meanwhile. A second signal of the same kind then kills relais while that step's child runs on, which can leave the claim in doubt. Should the first signal print one stderr line (what step is finishing, and its wall), and should a second signal be held off or say what it leaves behind?

## Look at

- `interrupt::defer` and its handler: what the first and a second signal do today.
- The `claim`, `launch` and `release` calls in `crates/relais/src/cli/programme/drive.rs`, which take no cancel flag by t70's choice.

## Answer looks like

A merged change, with a test: a signal during a held `claim` prints one stderr line at once, and a second signal of the same kind does not leave the claim's child running unowned (or the Resolution says why it may).
