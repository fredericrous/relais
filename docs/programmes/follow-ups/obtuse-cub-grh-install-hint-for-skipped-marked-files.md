+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["grh"]
+++
# grh install hint for skipped marked files

## Question

When `grh install` skips a file that carries the `greenlift:begin` mark, its
summary still suggests `grh install <part> --replace`. That command skips the
same file again, so the hint leads nowhere. The hint should not appear for
marked files.

## Look at

- `src/install.rs:1270-1274` in grh: the summary line that prints the
  `--replace` hint.
- The Resolution of [hasty-alder](../relais-modularise/hasty-alder-grh-releases-the-catalog-marker.md):
  the released grh 0.16.20 install run in a scratch home, which showed the
  skip.

## Answer looks like

- A marked file that `grh install` skips gets no `--replace` hint in the
  summary.
- A test pins that the summary for a marked skip names no `--replace`.
