# Reviews

Round 1 (body 024e8e6efad4): backend approve-with-changes (5: permanent failure, signal word, two tests, real-input check, Slots comment; 46k, 46 s); lang:rust approve-with-changes (5: test placement, signal order, NoCi, tests, comment; 68k, 75 s); tui approve-with-changes (3: one log line, check command, summary word; 49k, 45 s); unix approve-with-changes (3: exit status, one line, signal; 40k, 40 s). All applied.

Round 2 (body 41654350df44): tui approve (13k, 7 s); unix approve (1 low: "output still open", not "stderr still open"; 17k, 14 s); backend approve-with-changes (44k, 27 s); lang:rust approve-with-changes (46k, 37 s).

Codex (high): approve-with-changes.

## Carried into implementation

- A failed exit waits for stderr only, since stdout is unused (backend, lang:rust, unix).
- Verification also covers: a failed exit with stderr held, one with only stdout held (reports gh's stderr), a signal after the exit.
- Test a signal during a look-up that errors: `not filed (interrupted)`.
- The wrapper delegate is an optional field on `FakeCi`.
- Codex 1: a test where a descendant completes stdout after the child exits, before the wall: the whole output is returned.
- Codex 2: an exit-zero `gh` printing malformed JSON is refused too; a valid empty array then files once.
