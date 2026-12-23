+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Fast-forward the main relais checkout to origin/main

## Question

Filed from f192's final answer (PR #1292). The main relais checkout at
/Users/fredericrous/Developer/Perso/relais sat on a detached HEAD after the
f192 merge and was not fast-forwarded, so it is behind origin/main. Other runs
share that checkout. Fast-forward it to origin/main only when its tree is clean
and no other session holds it.

## Look at

- `greenbelay board --repo relais` before touching the checkout.
- `git -C /Users/fredericrous/Developer/Perso/relais status` and its HEAD.

## Answer looks like

The main checkout is on origin/main with a clean tree, or a reason it was left.
