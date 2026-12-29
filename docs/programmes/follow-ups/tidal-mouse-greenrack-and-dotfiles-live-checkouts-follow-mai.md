+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# greenrack and dotfiles live checkouts follow main

## Question

Filed from the answer of [sharp-hazel](../relais-modularise/sharp-hazel-consumers-repoint-uses-lines-to-greenharness-gre.md) (greenlift#1596). Its cleanup fast-forwarded the live checkouts and left the greenrack and dotfiles ones alone, because each was on another branch. Those two live checkouts still do not follow `origin/main`. Check each one's branch and whether it has unpushed commits. Fast-forward it to `origin/main` only when it is on `main` and clean; when it is on another branch, report the branch and do not switch it.

## Look at

- The sharp-hazel Resolution: the cleanup step, and the two repositories it names.
- [f291](f291-live-checkout-detached-behind-main.md): the same stale-checkout class for relais.

## Answer looks like

- For greenrack and for dotfiles, the live checkout's branch is named, and its HEAD equals `origin/main`, or the answer states why it does not (another branch, unpushed commits, a dirty tree).
- Nothing is switched, reset or dropped by this ticket.
