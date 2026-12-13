# Full reviews: Retire the handoff claim kind

## Round 1 (sonnet, all seats)

- backend: approve-with-changes (27.6k, 33 s). #1 medium concurrent claim over an old handoff file — accepted; #2 low keep watch.rs corrupt fixture — accepted; #3 low plugin grep — accepted; #4 low holds-until has no checker — rejected (repo convention); #5 low observability — rejected (claims log `expire` is the signal).
- lang:rust: approve-with-changes (26.6k, 27 s). #1 medium literal-TOML fixture — accepted; #2 medium `next --claim` and `holder == previous` tests named — accepted; #3 low widen grep — accepted; #4 low `toml::Table`, negative case — accepted; #5 low watch.rs:601 and mod.rs:981 — accepted, compiler-driven.
- lang:typescript: approve-with-changes (30.3k, 32 s). #1 medium `records()` readers in cli watch — rejected (`watch::sessions` names nobody for Unparsed; pause reader reads Parsed only); #2 medium fresh mtime + negative case — accepted; #3 low string kind — accepted; #4 low keep `Claim.kind` — accepted as text; #5 low holds-until — rejected.
- tui: approve-with-changes (19.1k, 19 s). #1 medium keep `next --claim` — rejected (ticket decides; fragment names the break); #2 low release over retired file — rejected (release sweeps first → Absent); #3 low silent `--previous` — accepted.
- unix: approve-with-changes (16.0k, 20 s). #1 medium name the break — accepted; #2 medium plugin tolerance of old values — rejected (no binary can return a live handoff view); #3 low silence stated — accepted; #4 low takeover grep — accepted; #5 low ENOENT — rejected (`Store::remove` ignores NotFound).

## Round 2 (resumed)

- backend: approve (31.7k, 11 s). Carried: run the concurrent test repeatedly; fixture keeps every field `reserve_handoff` wrote.
- lang:rust: approve (30.9k, 10 s). Carried: match `Refused` by variant; `--previous` test asserts empty stderr; grep `-i`.
- lang:typescript: approve-with-changes (34.3k, 9 s). Carried: the plugin grep must target the removed identifiers (`--previous`, `'previous'`, `'handoff'`, `memory.previous`, `◀ next`), since `previous` is an ordinary local elsewhere; concurrent test through the real `SlugLock`.
- tui: approve (23.7k, 8 s). Carried: fragment names `relais programme claim <slug> <id>`; grep anchored to identifiers.
- unix: approve (19.7k, 8 s).

## Codex

- codex (high effort): approve, no findings.
