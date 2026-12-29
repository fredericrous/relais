+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# hung origin reads wall test also fails on macOS

## Question

`hung_origin_reads_share_one_wall_across_resolutions` fails on macOS too, not
only on Ubuntu (super-window). Run alone on the Mac it failed 9 of 20 runs at a
load average of about 9. Why does it miss its wall on macOS, and what makes it
pass reliably on both?

## Look at

- `crates/greenlift-programme/src/programme/load.rs`: the test and the
  origin-reads wall it measures.
- The super-window ticket (PR #1638): its fix for the Ubuntu failure, to check
  whether it covers macOS.

## Answer looks like

A change that makes the test pass on macOS and Ubuntu, with 20 solo runs passing
on the Mac and the Ubuntu lint/test job green on main.

Filed by the fold of sunny-hazel (PR #1636).
