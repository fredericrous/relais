+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The pass summary names each wait reason

## Question

The pass summary shows only one reason when tickets waited for different ones.
Name each distinct reason (with its count). Low priority.

Filed by the fold of homey-quill (PR #1491), from its leftovers (second implementation-review round).

## Look at

- `crates/greenlift/src/cli/programme/drive/queue.rs`.

## Answer looks like

A test with two tickets waiting for different reasons: the summary names
both.

## Resolution

gist: the pass summary names each distinct wait reason with its count

When the ready tickets of a map wait for different reasons, the drive pass
summary now lists each reason with the number of tickets it holds, instead of
printing one reason for all of them. Tickets left to one node, or already on
it, count as one reason.
