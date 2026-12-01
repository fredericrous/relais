+++
type = "research"
mode = "afk"
status = "open"
blocked_by = ["t05-launcher-in-relais"]
repos = ["relais", "amont"]
+++
# Where the concurrency cap comes from

## Question

The cap of 3 is a constant and a slot count on the laptop. Once tickets run on the cluster the cap is cluster capacity. What does the driver read to know how many sessions it may start, and how does that join `homelab-offload` placement and the agents-many-nodes pod quota?

## Look at

- `greengate slots --json` (`cap`, `cores`, `held`, `waiting`) and `docs/plans/2026-11-10-host-slots-physical-cores.md`.
- `docs/programmes/homelab-offload/map.md` and the agents-many-nodes map.
- ADR-0015 on the admission budget.

## Answer looks like

One interface the driver calls for free capacity, with the laptop and cluster answers, and a list of what each other programme must expose. A recommendation for the fleet driver of t02's Out of scope: when it becomes worth building.

## Resolution
