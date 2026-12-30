---
status: done
branch: prog/fleet-orchestrator/even-bee-the-lease-fence-line-keeps-the-failure-reason-an
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/even-bee-the-lease-fence-line-keeps-the-failure-reason-an
plan-id: p-01MB40NRZC2ZE9JCD072YY0SF7
---
# Lease-fence line keeps reason

## Review panel

📍 relais · 1 phase · 1 release · 516 words · next: implement Phase 1. Panel: backend, lang:typescript, tui, unix (sonnet-5-6).
**Verdicts:** 4 approve; 0 carried; words 417 → 516 (×1.24).
👉 **Decide:** none — approved with the programme. codex (default): approve-with-changes, 1 carried.
**Changed by review:** `docs/cli.md` joins Phase 1; the usage-error strip is one tested pattern; the live check names its text.

## Picture

```
 stderr, exit 41       lease-fence.ts            transcript
+-----------------+   +----------------------+   +---------------------+
| greenlift:      |-->| own words            |-->| greenlift: <line>   |
|   <cause>       |   | + cut(<cause>)       |   | (host adds name)    |
+-----------------+   +----------------------+   +---------------------+
```

The fence cuts only the command's cause, and the host alone names the plugin.

## Goal

The `lease not checked` line of the ticket-session lease fence keeps the failure
reason and names the plugin once. A person reading it at 80 columns sees why the
check failed.

## Non-goals

- The deny lines (exit 26, 27) and the toasts: they do not go through `$.ui.log`.
- The Rust command's messages, the throttle, and the 160-character cap.

## Code review
- relais: backend, lang:typescript

## Behaviour

Today (one logged line; the host wraps it at 80 columns):
`greenlift: greenlift · lease not checked: greenlift native lease-fence exited 41: could not renew the …`
After:
`greenlift: lease not checked: lease-fence exited 41: could not renew the lease: ssh: …`

- The host puts `greenlift: ` before a `$.ui.log` line, so both lines the fence
  logs (`lease not checked`, `lease warning not shown`) drop their own
  `greenlift · `. `lease-fence.ts` holds the only `$.ui.log` callers.
- The fence's own words shorten to `lease-fence exited N` and
  `lease-fence did not run to its end:`. A command line that starts
  `greenlift native lease-fence: ` (the invalid-session usage error) loses that
  start, as one starting `greenlift: ` already does. `exitCause` selects and
  strips both starts with one pattern,
  `/^greenlift(?: native lease-fence)?: /`.
- The 160-character cap applies to the cause alone (the command's line, or the
  thrown error's message), never to the fence's words. A longer cause keeps its
  first 100 and last 59 characters (today 60 and 99, of which the prefix took
  40): an error chain names what failed, then why, before any trailing state.

## Phases

- [x] Phase 1: `claude-plugin/hooks/lease-fence.ts`,
  `claude-plugin/tests/lease-fence.test.ts`, the two quoted lines and the cut
  in `docs/cli.md`, and the release note `changes/lease-fence-line.md`.

## Decision log

- 2026-12-30: written by the ticket session; the programme's approval covers it.
- 2026-12-30: both of the ticket's options for the cut (shorter words, cap on
  the cause alone), since the shorter words also remove the second `greenlift`.

## Verification

- Phase 1, tests: `make plugin` → 677 pass, 0 fail. The cases: the long ssh
  failure keeps its reason; the usage error after a warning line logs the reason
  alone; 160 characters stay and 161 are cut, for the command's line and a thrown
  error (Codex's carried finding).
- Phase 1, live: 80-column tmux, Claude Code 2.1.358, the worktree's plugin, a
  stand-in `greenlift` exiting 41 → `greenlift: lease not checked: lease-fence
  exited 41: could not renew / the lease: ssh: connect to host homelab port 22:
  Operation timed out; / xx…`, wrapped, one `greenlift`; the tool call ran.

## Outcome

Shipped in one phase; the live line at 80 columns shows the reason. Left undone:
a multi-line command error still loses its later lines (the command prints one
line by contract).

## Implementation review

- implementation-review: approve (98k, 39 s); plan closed here; header and docs rewrap deliberate: wording only.
- backend: approve, no finding (59k, 27 s).
- lang:typescript: approve-with-changes (46k, 27 s); deliberate: labelled tuple, whole-line tests catch a swap; `includes` asserts and wrap are style.

## Full reviews (reference)

Round 1, all approve-with-changes: backend (41k, 44 s; docs, live setup, long
input), lang:typescript (30k, 31 s; docs, the usage-error strip), tui (36k,
28 s; on-screen text, docs), unix (37k, 41 s; on-screen text, multi-line error,
rejected). Round 2: all four approve, no new finding (about 82k, 21 s).
Codex: approve-with-changes, one medium, carried into implementation: replace
the 160-character test with 160 and 161 character cases for both the command's
line and a thrown error, asserting the whole line.

<!-- panel: repos=relais adds= reviewers=backend,lang:typescript,tui,unix body-sha=edaf183892ba -->
