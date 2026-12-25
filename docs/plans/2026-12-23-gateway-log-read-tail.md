---
status: done
branch: prog/fleet-orchestrator/lithe-statue-gateway-log-read-command-tail
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/lithe-statue-gateway-log-read-command-tail
plan-id: p-01MAJEWP97T35HJB8PSVPK3440
---
# Gateway log read tail

## Review panel
👉 **Decide:** none — approve if a docs-only correction of the read is enough.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet).
**Changed by review:** forbid `--prefix`/`--timestamps`; only a successful read is `Ok`; no completeness claim.
**Verdicts:** 4 approve-with-changes, then 3 approve, 1 approve-with-changes; 1 carried; ⚠ codex: usage limit (exit 1).

## Picture

```
kubectl logs -l … --since-time=…           10 lines a pod, exit 0
kubectl logs -l … --since-time=… --tail=-1  no line cap (current file)
                        |
                        v
        relais::actor_denials::read(text)
```

The parser reads what it is given, so the flag decides which denials it sees.

## Goal
The person or a future coordinator who follows t51's reading path gets the
gateway's current log file, not its last 10 lines. t51 no longer says that no Loki
exists. No goal of the map's `## Goal anchor` is named by this ticket: it has
no `serves` key.

## Non-goals
No behaviour change in the parser. No grant, cluster or homelab change (that is
the ticket `good-moon-coordinator-reads-gateway-log`). No map edit.

## Code review
- relais: backend, lang:rust (unix, tui left out: no command or output changes)

## Behaviour
- t51's "Reading path" command passes `--tail=-1` and says why.
- t51 drops its `--prefix` advice for a second replica, and says to pass neither
  `--prefix` nor `--timestamps`: the parser skips a prefixed line in silence.
- t51 says Loki runs on the monitor cluster, that homelab's `monitoring/loki`
  Service is an empty stub, and that Loki was down on 2026-12-23. Its follow-up
  2 says a Loki query is no narrower grant: any reader who sends the tenant
  header reads every homelab pod.
- The module doc of `actor_denials` says the same two things about the read,
  that only a `kubectl` that exits 0 gives `Ok` text, and that the current log
  file may still have lost lines to a rotation.

## Phases
- [x] Phase 1 — correct t51 (command, Loki bullet, follow-up 2) and state the
  flag in the parser's module doc:
  `docs/programmes/homelab-offload/t51-actor-denials-from-gateway-log.md`,
  `crates/relais/src/actor_denials.rs`,
  `docs/programmes/fleet-orchestrator/lithe-statue-gateway-log-read-command-tail.md`

## Verification
- `kubectl logs --help` states the default of `--tail` with a selector.
- On the live gateway (read only), over a window holding more than 10 lines,
  each `kubectl` exits 0; without `--tail=-1` the count is 10 a pod, with it
  higher, and `--prefix` makes no line start with `{`.
- Every `app=atenet-egress` command in t51 carries `--tail=-1` (grep).
- `cargo test -p relais --lib actor_denials` still passes (the doc compiles).
- `relais programme check docs/programmes/fleet-orchestrator` and
  `… docs/programmes/homelab-offload` exit 0.

## Decision log
- 2026-12-23 — the statement sits in its own paragraph after the module doc's
  summary paragraph, because the open branch of
  `azure-shore-actor-denials-typed-and-loud` rewrites the lines below it and
  `read`'s doc.

## Verification results
| Check | Observed (2026-12-23) |
| --- | --- |
| `kubectl logs --help` | `--tail` is -1 with no selector, "otherwise 10, if a selector is provided" |
| live gateway, since 2026-12-21, one pod | exit 0 each: 10 lines by default, 2158 with `--tail=-1`, none starting `{` or `[egress]` with `--prefix` added |
| selector matching no pod | exit 0, empty stdout, "No resources found" on stderr |
| grep `app=atenet-egress` in t51 | one command, it carries `--tail=-1` |
| `cargo test -p relais --lib actor_denials` | exit 0; `cargo doc -p relais --no-deps` exit 0 after the review fixes |
| `relais programme check`, both programmes | exit 0 |
| rebased on PR 1333 (typed reads), 2026-12-24 | doc names `LogReadError` and `Skipped::malformed`; `cargo test` and `cargo doc` exit 0; a prefixed line is now counted, not skipped in silence |

## Implementation review
- implementation-review (opus): approve; contradiction, wording, lost-lines, gist lines fixed; 92k, 30k, 24k, 90k, 72k.
- backend (sonnet): approve; restart, empty selector fixed; deliberate: good-moon, t64 (other tickets), empty selector not repeated in t51; deliberate: stderr hint, third Unknown case in gist, how to detect an empty selector.
- lang:rust (sonnet): approve; `read` link fixed; 44k/15 s, Delta 18k/11 s.

## Full reviews (reference)
- backend: round 1 approve-with-changes (prefixed lines dropped, expected results, overclaim, follow-up 2), 31k, 28 s; round 2 approve.
- lang:rust: round 1 approve-with-changes (summary paragraph, overclaim, live window), 33k, 35 s; round 2 approve.
- tui: round 1 approve-with-changes (`--prefix`, expected counts), 28k, 18 s; round 2 approve.
- unix: round 1 approve-with-changes (`--prefix`, exit status, live window), 26k, 26 s; round 2 approve-with-changes, low, carried into implementation: the module doc names both streams, stdout as `Ok`, stderr in `Err`.
- codex: not run, usage limit reached on both attempts.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=72f5f2efe872 -->
