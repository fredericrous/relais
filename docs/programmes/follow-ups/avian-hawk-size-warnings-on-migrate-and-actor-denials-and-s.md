+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Size warnings on migrate and actor_denials and scripts

## Question

greenspotter's size check warns that `migrate/mod.rs` (1931 lines) and `actor_denials.rs` (323 lines) are over their limits and that the `scripts` shell directory holds 869 lines (limit 800). It also reports that no feature file owns the release or migrate paths. Split or waive each with a `holds-until:` line, and add the feature file.

## Answer looks like

- The size check reports none of these, or each has a dated waiver.
- A feature file names the release and migrate paths.
