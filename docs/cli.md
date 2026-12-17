# relais command line: viewers

## relais slots

```
relais slots [--once] [--ascii] [--width N] [--height N]
```

Shows the host slot holders (repository, command, age) and the queue behind
them (`#n`, repository, command, time waited), one block per pool, as a bar
of boxes: `[#]` held, `[ ]` free. It never waits for the admission lock
(it takes it briefly when free), takes no slot and writes nothing to the slot
directory.

- On a terminal at both stdin and stdout it runs full-screen and refreshes
  every second. `?` lists the keys (any key closes the list), `q` quits, any
  other key answers "no such key; ? for help". A read that fails keeps the
  last frame, marked STALE in the header.
- With `--once`, or when stdin or stdout is not a terminal, it prints one plain
  frame without escape sequences and never reads stdin.
- `--width` and `--height` apply to the plain frame (else `COLUMNS`, `LINES`,
  the terminal's size, 80x24); on a terminal they need `--once`. Below 40x8
  the frame says the terminal is too small, with its size. Width counts
  characters, so wide glyphs (CJK, emoji) are not supported.
- `--ascii`, `RELAIS_GRAPH_ASCII=1`, `TERM=dumb` or a non-UTF-8 locale draw
  ASCII glyphs; `NO_COLOR` (any non-empty value) is the only colour switch,
  as for `programme graph`; here it also turns off bold and dim.

The tick keeps `relais slots` open in herdr's `orchestrator` space, tab
`slots`, pane `slots`. A closed pane is made again on the next tick; one that
exits before the next tick (an installed binary without `relais slots`) is
made again at most once per 5 ticks. Nothing is done when `RELAIS_HERDR=off`.
A tab or pane of that space that the tick did not make is never touched.

Exit codes: 0 done, 1 the slots could not be read, 2 usage, 128+n when a
signal ended it (130 for Ctrl-C).
