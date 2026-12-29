+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Quote the next: git line for cmd.exe on Windows

## Question

Production prints the `next: git -C '<path>' …` line with POSIX single quotes
(`shell_quote` in `shared_state/node.rs`). `cmd.exe` on Windows does not honour
single quotes, so pasting that line there gives git a path that still contains
the quote characters. The fleet_claim test was made to match the quoted form
(dandy-coyote, #1498); the quoting itself is what needs a Windows-correct form.

## Look at

- `shared_state/node.rs`, the `shell_quote` helper and its `next:` caller.
- `crates/greenlift/tests/fleet_claim.rs`, the
  `a_shared_state_with_no_shared_key_is_refused_with_the_next_command` assertion,
  which pins the quoted form and must follow the change.
- `crates/greenlift/src/cli/programme/drive/reads.rs`, `origins_line`: the
  `git --git-dir=` command it prints also uses POSIX single quotes, which
  `cmd.exe` passes through to git (found by long-dome, PR #1625); its test
  `the_origins_line_names_both_groups_capped_and_reads_a_timed_out_one` pins
  the quoted form per OS.

## Answer looks like

The `next:` line is correct to paste on Windows (cmd.exe and PowerShell) and on
POSIX shells, with the test asserting the new form on every platform.
</content>
