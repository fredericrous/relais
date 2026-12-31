+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Test evidence counts RuleTester cases added to a test file

## Question

A relais run with `model_added` authorship reported its `test` evidence as "adds no
test", and so ended `failed`, when the patch added `RuleTester` cases to an existing
test file (greenrack `packages/eslint-plugin`, run `run-663e2349948c0-13367`, which
became greenrack#465). How does the evidence decide a patch adds a test, and how
should it count new cases inside a test file that already existed?

Found by greenrack follow-ups f23.

## Look at

- The `test` evidence check and how it reads the patch for added tests.
- The run record of `run-663e2349948c0-13367`: its patch and evidence.

## Answer looks like

A relais PR where a patch that adds test cases (a new `it`/`test` call, or new
entries in a `RuleTester` `valid`/`invalid` array) to an existing test file counts as
adding a test, with a regression test built from that run's shape.
