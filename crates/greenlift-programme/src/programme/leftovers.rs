//! The leftovers rule every brief carries (split out of `drive` so that
//! `launch` and `watch::roots` need not reach up into it).

/// How a leftover item is sorted, one text for every brief that must not
/// leave a list for the person. A ticket session reports its "file" and
/// "hold" items under a `leftovers:` heading and files nothing; a fold files.
pub const LEFTOVERS_RULE: &str = "Leftovers: sort every item the answer would leave undone, under any \
heading (\"still open\", \"yours\", \"next steps\", \"not done\", \"by hand\", carried review findings, a \
choice, an inbox note). Do it: a step a tool on this host can do and that the ticket or its plan names, \
destructive or not, since its plan was reviewed (run the command, merge on green, fast-forward, remove the \
worktree, re-run the rollout); ticket sessions only, a fold never executes. File it: anything else a machine \
could do, as an `afk` ticket named by id, in this map when it lies within the Destination, else in the \
follow-ups map of the repository concerned; this covers implementation-review findings left unfixed and \
every unplanned step, destructive ones above all (a plan panel's carried findings stay in the plan; an \
inbox line counts only once filed at the run's boundary). File each ticket with `greenlift programme \
new-ticket <slug> --name \"<name>\"`, which prints its id and path and writes the file; never pick or \
increment an id yourself, and when it exits 23 (the forge holding the ids cannot be reached) put the line \
back in the inbox and file nothing. Before filing, reuse an open ticket with the \
same subject in the map; a ticket filed by a fold, and a `grilling` ticket, files no further `grilling` \
ticket, and a retried fold files nothing twice. A ticket session files nothing and touches no other \
ticket or map section: it lists its \"file\" and \"hold\" items in its report under a plain `leftovers:` \
heading, and the fold files them. Decide it: a choice. Take the recommended option and record \
`decided-by: agent (ADR-0080)`; when it is too big for this run, file a `grilling` ticket, which the drive \
also decides (the Goal-anchor `contradicts` path stays the person's). Hold it for the person: only a \
secret the agent cannot read, sudo or a physical step; file it as a `mode = \"hitl\"` ticket with the \
exact commands, and name it. Rework that survives its delta is held as today, with no ticket. Never address a list to the person (\"yours\", \"you need \
to\", \"for the person\").";
