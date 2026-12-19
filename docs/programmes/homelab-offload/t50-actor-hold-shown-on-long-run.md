+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["homelab", "relais"]
+++
# The actor's Stop hook holds a session through a run of over five minutes

## Question

t47's `hold-for-run.sh` Stop hook was shown only on stubs and on a run of about 30 s, where the worker's own notification also woke the session. Show the hold itself: a run of over 5 minutes in an actor, ending `accepted`, with the session kept alive by the hook alone.

## Look at

- t47's Resolution (`t47-actor-image-hook-and-run-wait.md`), the Wait and Follow-up bullets.
- an-t48 (the image) in the homelab repository.

## Answer looks like

A run of over 5 minutes in an actor that ends `accepted`, the session replying after it, and evidence that no model turn or worker notification woke the session in between.
