# Full reviews: The driver's refill reads watch

All seats ran on sonnet. Codex was not run (ticket agent).

## Round 1 (body d79b76b82437)

- **backend** — approve-with-changes (16k, 12 s). 1 medium: relaunch only on the `freed` stderr line, accepted. 2 medium: a fixture dry-run of the prose, rejected (a model reading prose observes nothing; a piloted `watch` run instead). 3 low: say stdout vs stderr, accepted. 4 low: panel section pending, filled. 5, 6 low: no change.
- **tui** — approve-with-changes (13k, 11 s). 1 high: held lines in the `<ticket name>: held: <reason>` format, one per ticket, accepted. 2 medium: exit 1 prints `held: watch failed`, accepted. 3 medium: `ended` prints no line here, accepted. 4 low: full session id, resume command last, accepted. 5 low: `skipped … now dead` held as `watch unknown`, accepted.
- **lang:rust** — approve-with-changes (18k, 20 s). 1 high: the frontier's "no `prog/` branch" needs the freed exception, accepted. 2 high: list the pin phrases, accepted. 3 medium: exit 1 continues, unlike step 2, accepted. 4 medium: stdout only, accepted. 5 medium: `ticket` role filter, accepted. 6 low: pin the protocol clause, accepted. 7 low: replace the grep check, accepted.
- **unix** — approve-with-changes (13k, 16 s). 1 high: separate the streams into files and keep `rc`, accepted. 2 high: exit 1 after a partial free relaunches only `freed` sessions, accepted. 3 medium: a `dead` row with no `freed` line is held, accepted. 4 low: pin the redirect, accepted.

## Round 2 (body 0d7a10a725cc, then 0f369711d939)

- **backend** — approve-with-changes (22k, 11 s; rebind 25k, 7 s). 1 medium/low: a throwaway-programme `--end-dead` run, carried into implementation (the `freed {session}: {n} claims` line was read in `crates/relais/src/cli/programme/watch.rs:203`). 4 low: define `$tmp`, applied.
- **tui** — approve (17k, 9 s; rebind 3 s). 1 low: `mktemp -d`, applied. 2 low: nested backticks in the pin phrase, carried (a Rust string in the test).
- **lang:rust** — approve-with-changes, then approve on the rebind (22k, 9 s; rebind 3 s). A high: the pin phrase did not match the text, applied. B medium: `$tmp`, applied. C low: keep a prefix, kept.
- **unix** — approve-with-changes, then approve on the rebind (16k, 8 s; rebind 52 s). 5 medium: fresh `mktemp -d` per refill, applied. 6 low: "unseen" reworded, applied.
