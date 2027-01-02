+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# keen-silo's dated records still say SIGTERM always removes ref locks

## Question

vacant-harp (greenlift PR #1937) corrected the claim that git removes its lock files on SIGTERM or SIGINT in the live docs and comments, and named the ref-write window where a 0-byte lock can stay. Two dated records still state the claim without the exception: the 2026-12-31 keen-silo fold line in `map.md` and keen-silo's Resolution. Should each get one appended dated correction that keeps the original sentence?

## Look at

- `docs/programmes/fleet-orchestrator/map.md`: the 2026-12-31 keen-silo fold line, in the fold log near the end of the file.
- `docs/programmes/fleet-orchestrator/keen-silo-programme-load-and-stranded-git-calls-sigkilled.md`: its Resolution.
- `docs/programmes/fleet-orchestrator/t69-killed-probe-leaves-no-git.md`: a grep for the claim also matches it; check whether its sentence states the claim.
- `docs/programmes/fleet-orchestrator/vacant-harp-the-stranded-doc-comment-says-sigterm-always-rem.md`: its Resolution, for the wording to match.

## Answer looks like

Each dated record gets one appended correction that names the ref-write window and the 0-byte lock, and keeps the original sentence. A grep for "remove the ref locks" and "lock files on SIGTERM" then finds each hit either corrected or marked as a dated history line. `relais programme check` exits 0.
