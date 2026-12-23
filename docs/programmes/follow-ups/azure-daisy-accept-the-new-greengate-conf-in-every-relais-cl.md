+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Accept the new greengate.conf in every relais clone

## Question

Filed from f192's final answer (PR #1292). Changing `greengate.conf` leaves a
clone's copy untrusted until `greengate trust` accepts it. The laptop is trusted.
Every other relais clone on this host needs the same. Run `greengate trust` in
each clone under ~/Developer that holds this repository, after checking that
the clone's `greengate.conf` matches origin/main. Name any clone on another host
as not reached.

## Look at

- `git -C <clone> status` and the clone's `greengate.conf` in each clone.
- `greengate trust --help` for its exact command.

## Answer looks like

Each clone on this host reports trusted, and the clones on other hosts are named
as not reached.
