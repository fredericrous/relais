---
status: active
branch: prog/fleet-orchestrator/zen-canyon-stranded-fetch-gives-an-interrupted-stop-its-own
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/zen-canyon-stranded-fetch-gives-an-interrupted-stop-its-own
plan-id: p-01MB8432WK9BDDJZ69H2AKM6GR
---
# Stranded fetch interrupted variant

## Review panel

📍 relais · 1 phase · 367 words · next: wait for spicy-jar to merge, then implement. Panel: backend, lang:rust, tui, unix (sonnet), codex (high).
**Verdicts:** 4 approve-with-changes, then backend approve-with-changes; codex approve; 1 carried; words 351 → 367 (×1.05).
👉 **Decide:** none — approve if the variant waits for spicy-jar and widens its lock-sweep match.
**Changed by review:** binary-target tests; wait for spicy-jar; test the mapping through `From`.

## Picture

```
 ReadFailure     today                    after this plan
 -----------     -----                    ---------------
 Interrupted --> NotRun("interrupted")    Interrupted
 Failed(c)   --> NotRun(c)                NotRun(c)
```

An interrupted fetch used to travel as a text inside NotRun, after this plan
it travels as its own variant, and it prints the same line.

## Goal

A stop of `stranded`'s board fetch is a typed end of its command, not a text
that looks like a spawn or timeout cause. Nothing the person sees changes.

From the ticket: "An interrupted fetch ends as `CommandEnd::Interrupted`, no
string compare remains, and the stranded tests for SIGINT and SIGTERM still
pass." The map has no `## Goal anchor`.

## Non-goals

- No change to the printed line, the exit status or the `read_again` command.
- `ForgeError::Interrupted` and `ReadFailure` stay as they are.
- No change to how the fetch is signalled or killed.

## Code review
- relais: backend, lang:rust (unix left out: no change to how a process is signalled, waited for or killed; tui left out: no output change)

## Behaviour

`output` in `crates/greenlift/src/cli/programme/stranded/repository.rs` maps
`ReadFailure::Interrupted` to `CommandEnd::Interrupted` and
`ReadFailure::Failed(cause)` to `CommandEnd::NotRun(cause)`, through an
`impl From<ReadFailure> for CommandEnd` that a unit test calls for both
variants. `CommandError`'s
`Display` prints `<program>: interrupted` for the new variant, byte for byte
what it prints today.

Implementation starts only once the sibling ticket spicy-jar is on main. It adds `fetch_board`, which
removes the ref locks a stopped fetch left when `output` ends as
`CommandEnd::NotRun(_)`. An interrupt is such an end, so this branch makes its
match `CommandEnd::NotRun(_) | CommandEnd::Interrupted`; its tests in
`crates/greenlift/tests/programme_stranded.rs` hold this.

## Phases

- [ ] Phase 1 — add `CommandEnd::Interrupted`, map it in `output`, print it,
  and test the mapping and the printed line: `crates/greenlift/src/cli/programme/stranded/repository.rs`,
  `crates/greenlift/src/cli/programme/stranded/repository/tests.rs`

## Verification

| input | expected |
|---|---|
| `cargo test -p greenlift --bin greenlift stranded` | passes, and the output names the new `Display` test |
| `cargo test -p greenlift --test programme_stranded` | passes, SIGINT and SIGTERM cases included |
| `grep -c '"interrupted"' crates/greenlift/src/cli/programme/stranded/repository.rs` | `0`: no bare literal and no compare |
| `cargo clippy -p greenlift --all-targets` | no warning |

No release note: nothing a user sees changes.

## Full reviews (reference)

- backend (sonnet): approve-with-changes, 4 findings (1 high --lib, 1 high merge order, grep, unix reason), 43k, 71 s. Round 2: approve-with-changes, 1 low (phase line), 54k, 54 s.
- lang:rust (sonnet): approve-with-changes, --lib, mapping test, merge order, grep; 38k, 41 s.
- tui (sonnet): approve-with-changes, --lib, grep; 36k, 38 s.
- unix (sonnet): approve-with-changes, --lib, grep; 37k, 36 s.
- codex: approve, no new findings.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=207195cb2e72 -->
