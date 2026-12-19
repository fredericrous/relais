+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Add the main-red guard to the feature map

## Question

Filed from the main-red guard's implementation review (drift notes). The
guard added the `relais programme next-id` verb, the `repairs_main` ticket
key, the `RELAIS_MAIN_RED_GUARD` switch, the `[drive] main_red_guard`
key in `machine.toml` and the `main_ci` key of `relais programme list
--json`. None of them has a feature-map entry. Which entries does the map
need, and do they pass the repository's feature-map check?

## Look at

- The repository's feature map and its check (find them from `AGENTS.md`).
- `changes/main-red-guard.md` and `docs/plans/2026-12-18-main-red-guard.md`
  for what shipped.

## Answer looks like

One feature-map entry per new verb, key and switch, each naming its tests,
landed in a PR whose checks pass.
