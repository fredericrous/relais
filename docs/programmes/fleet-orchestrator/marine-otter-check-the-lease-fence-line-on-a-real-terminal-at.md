+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# check the lease-fence line on a real terminal at 80 columns

## Question

From muddy-ermine (greenlift PR #1671): the lease-fence line
(`greenlift · lease not checked: <cause>; the tool call runs, the next one asks
again`) was checked only in the debug log. Check how it renders in an
interactive terminal at 80 columns with a long cause (for example a command's
own long stderr line), and whether it reads cleanly there.

## Look at

- `claude-plugin/hooks/lease-fence.ts` and the line it writes, as merged in
  greenlift PR #1671 (merge commit 333190b7bc).
- The width rule for drive output: the `features/work-programme-tickets.md`
  80-column rule.

## Answer looks like

A captured interactive-terminal view at 80 columns, with a long cause, showing
the line wrapped or cut readably; or a ticket that names the wrapping defect and
its reproduction.

## Resolution

gist: at 80 columns the lease-fence line wraps cleanly in the interactive transcript, with a long cause, a long path or wide characters; no layout defect.

Checked on 2026-12-30 with Claude Code 2.1.358 in a tmux pane of 80 columns, with the
plugin of `d940e59e85`. A stand-in `greenlift` on `PATH` wrote a long stderr line and
exited 41, 42, then 43, one per tool call; the causes are invented, the hook and the
terminal are real. All three calls ran. As captured:

```text
  Ran 3 shell commands
∷ greenlift: greenlift · lease not checked: greenlift native lease-fence
  exited 41: could not renew the …er 9 seconds; the shared state was
  last read 2026-12-30T10:41:07Z and the lease lapses in 4 minutes; the
  tool call runs, the next one asks again
∷ greenlift: greenlift · lease not checked: greenlift native lease-fence
  exited 42: could not open /User…ne-otter-check-the-lease-fence-line-o
  n-a-real-terminal-at/bd79d41c-2c60-48fa-aab4-c53d79c6e69b.json; the
  tool call runs, the next one asks again
∷ greenlift: greenlift · lease not checked: greenlift native lease-fence
  exited 43: le bail n’a pas été
  …た共有状態が応答しませんでした共有状態が応答しませんでした共有状態が
  応答しませんでした共有状態が応答しませんでした共有状態が応答しませんで
  した共有状態が応答しませんでした共有状態が応答しませんでした; the tool
  call runs, the next one asks again
```

- **Wrap**: the host breaks between words and indents each following line by two columns.
  Nothing passes column 80 and nothing is cut by the terminal. A path with no space is
  broken inside, at the column limit. Japanese text, two columns a character, wraps too,
  and the colour codes in its stderr are gone.
- **Length**: 4 lines for the first two causes, 6 for the wide one.
- **The cut inside the cause** (`CAUSE_CAP`, 160 characters) reads as a cut, but it keeps
  little of the start: `greenlift native lease-fence exited 41: ` takes 40 of the 60
  characters kept there, so 20 are left for the command's own line. In the first cause
  the dropped middle held the reason (`ssh: connect to host … Operation timed out`). The
  same cut is in the debug log, so the full cause is in neither place.
- **The name shows twice** (`greenlift: greenlift · …`): the host adds the plugin's name
  before the line's own.
- Not checked: the exit 28 toast, and terminals other than tmux.

Reproduce: put a `greenlift` script that writes to stderr and exits 41 first on `PATH`
through `claude --settings` (`env.PATH`; a `PATH` in the user settings overrides the
shell's), set `GREENLIFT_SESSION_ID`, start `claude --plugin-dir claude-plugin` in an
80-column pane, and ask for one Bash call.
