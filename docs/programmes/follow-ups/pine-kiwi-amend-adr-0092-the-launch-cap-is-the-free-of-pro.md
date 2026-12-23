+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["decisions"]
+++
# Amend ADR-0092: the launch cap is the free of programme capacity

## Question

Amend ADR-0092 (`work.programme-map`) where it says the driver starts "at most 3, within `greengate slots`": it should say "within the free of `relais programme capacity`", since drive-only t24 dropped the constant 3 (found 2026-12-02).

## Look at

- `~/Developer/Perso/decisions/docs/adr/0092-drive-is-the-only-mode.md` (the sentence quoted above)
- `docs/programmes/drive-only/t24-programme-capacity-command.md` in this repository

## Answer looks like

An amendment to ADR-0092 in the decisions repository with the new wording, and the vendored packs refreshed the way that repository does it.

## Done when

- ADR-0092 no longer says "at most 3".
- The decisions repository's own checks pass.
