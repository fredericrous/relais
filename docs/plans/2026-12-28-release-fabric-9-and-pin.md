---
status: done
branch: prog/fleet-orchestrator/grim-cork-release-relais-fabric-with-the-batched-prune-and
repos: [relais, relais-fabric, homelab]
adrs: []
ticket: relais:fleet-orchestrator/grim-cork-release-relais-fabric-with-the-batched-prune-and
plan-id: p-01MAYQS5VYEARTN51R5ETDYY9D
---
# Release fabric.9 and pin it

## Review panel
👉 **Decide:** none — approve if releasing main as `fabric.9` (#32 and #33's audit expiry) and pinning homelab to it is the step.
**Changed by review:** #33's audit delete stated, exported first and verified; a pre-roll lock check; `fabric.10` if the release half-fails.
📍 relais, relais-fabric, homelab · 4 phases · 4 releases · next: Phase 2: bump FABRIC_N in relais-fabric. Panel: backend, platform (sonnet-5-6), codex.
**Verdicts:** 1 approve, 1 approve-with-changes; codex approve-with-changes; 3 carried; words 913 → 1121 (×1.23).
📄 Full reviews: [reviews](2026-12-28-release-fabric-9-and-pin.reviews.md)

## Picture

```
 relais-fabric main          registry               homelab
 899d34f #27 batched prune
 4d303ab #31 -------------> 0.124.0-fabric.8 -----> main-4d303ab (live)
 59c83c1 #32 schema lock
 8de5fb2 #33 audit expiry
 <merge> FABRIC_N 8 -> 9 -> 0.124.0-fabric.9 -----> main-<merge>
                            git tag at <merge>      both containers
```

The batched prune already rides `fabric.8`, which is live. What is not live
is #32 and #33; one `FABRIC_N` bump releases them, and the homelab pin moves to
that build.

## Goal

The homelab `relais-primary` deployment runs a released relais-fabric image
that carries ample-crate's batched prune (#27) and famed-cup's lock around
the migrations (#32). Both containers start, reach the `protocol` line and
stay at 0 restarts.

What was found before writing this: `v0.124.0+fabric.8` was cut by the
`Build images` run on `4d303ab` (#31), which is after `899d34f` (#27). So the
batched prune is released and live already (homelab pins `main-4d303ab`).
#32 (`59c83c1`) and #33 (`8de5fb2`, square-torch's audit expiry) came after
it, and their builds left the `fabric.8` tag in place. The next release is
therefore `fabric.9`, and it also carries #33.

## Non-goals

- No code change in relais-fabric: the release is the `FABRIC_N` bump alone.
- No change to the homelab manifest besides the two `image:` lines and the
  comment above them.
- `schema: db error` naming no cause (famed-cup's leftover) stays with the
  fold that files it.

## Code review
- relais: none — markdown only
- relais-fabric: none — markdown only (and the `FABRIC_N` counter)
- homelab: platform (backend left out: an image pin, no code)

## Behaviour

- The release: relais-fabric's `Build images` workflow runs on a push to
  `main` that touches `FABRIC_N`. With `FABRIC_N` at 9 and `RELAIS_VERSION`
  at `v0.124.0`, it builds both images, tags them `0.124.0-fabric.9` (absent
  from the registry, so the tag is new) and pushes the git tag
  `v0.124.0+fabric.9` at the merge commit. That workflow is the release: no
  hand tag is pushed (the workflow makes it, and only when both image tags
  were new).
- The pin: both containers of `kubernetes/homelab/apps/relais-primary/deployment.yaml`
  move to `relais-primary:main-<merge sha7>@<digest>`, the digest read from
  the registry for `0.124.0-fabric.9` and for `main-<sha7>` (the two must
  agree). The deployment uses `Recreate`: the primary is down for the drain
  plus the start, seconds, and nodes fail closed meanwhile (as every roll).
- On start, the new binary takes the `schema` advisory lock, applies the
  migrations (0012 adds `audit_kind` on `audit`, 257 rows live today, read on
  2026-12-28), and serves. Two containers starting at once: the later one
  prints `waiting for the schema lock`, then serves.
- From its start the new binary also deletes audit rows older than 7 days that no
  ticket or event lease keeps, except the newest of each (`op`, `outcome`) (#33).
  The delete is not undone by a rollback; the export under Verification is the copy.

## Phases

- [x] Phase 1 (relais): this plan
  (`docs/plans/2026-12-28-release-fabric-9-and-pin.md`), as the branch's
  first commit.
- [x] Phase 2 (relais-fabric): `FABRIC_N` from `8` to `9` (that file alone),
  and the pointer plan `docs/plans/2026-12-28-release-fabric-9-and-pin.md`.
  One PR, merged on green. Then the `Build images` run on the merge commit
  is read to `conclusion` `success`, its summary names
  `git tag v0.124.0+fabric.9 created`, and `git ls-remote --tags origin 'v0.124.0+fabric.9'`
  points at the merge commit. If the run fails after pushing either `0.124.0-fabric.9`
  image tag, a rerun makes no git tag: bump `FABRIC_N` to 10 in a new PR and pin that.
- [x] Phase 3 (homelab): the two `image:` lines and their comment in
  `kubernetes/homelab/apps/relais-primary/deployment.yaml` move to the new
  digest, and the pointer plan `docs/plans/2026-12-28-release-fabric-9-and-pin.md`.
  One PR, merged on green. Flux reconciles (`flux reconcile kustomization`
  when it lags), and the roll is checked as in Verification.
- [x] Phase 4 (relais): the Resolution, `status = "closed"`, in
  `docs/programmes/fleet-orchestrator/grim-cork-release-relais-fabric-with-the-batched-prune-and.md`,
  and the verification results in this plan. One PR, merged on green.

## Verification

- Phase 2: `git merge-base --is-ancestor 899d34f <merge>` and the same for
  `59c83c1` → both exit 0. The `Build images` run on the merge commit →
  `conclusion` `success`, no `already exists: left in place` warning; the
  registry answers 200 for `relais-primary:0.124.0-fabric.9` with the same
  `Docker-Content-Digest` as `main-<sha7>`; the git tag exists at the merge.
- Phase 3, before the roll: `SELECT count(*) FROM audit` is still a few hundred, and
  `pg_stat_activity` / `pg_locks` show no open transaction holding a lock on `audit`
  other than short-lived ones from the live primary.
- Phase 3, before the merge: `kubectl kustomize kubernetes/homelab/apps/relais-primary`
  renders, and two `image:` lines carry the new digest. The image is pulled
  once by digest (the registry answers it with the pull credential) so a
  bad digest is caught before `Recreate` takes the old pod down.
- Phase 3, after the merge: the new pod is `2/2` Ready on the new digest;
  each container's log has `relais-primary: protocol 1 on 0.0.0.0:8080` (and
  `:8081`), no `schema: db error`; after 10 minutes both containers show 0
  restarts; the `audit_kind` index exists; `lease` and `fleet_row` counts are
  not lower than before the roll (11 and 0 on 2026-12-28).
- Phase 3, expiry: the `audit` rows are saved to a CSV before the merge. After the
  roll, the rows missing from the table are all older than 7 days, their number
  matches the `expired <n> audit rows` lines (no line if none was eligible), and
  no log has `audit expiry failed`.

## Rollback

Revert the homelab PR: the pin goes back to `main-4d303ab` (`fabric.8`).
The schema files are idempotent and applied at every start with no version
table, so `fabric.8` serves over a database that has `audit_kind`. Its prune lacks the
`a.op || ''` guard and may be planned on that index: harmless at a few hundred
rows; if prune slows, `DROP INDEX audit_kind`. The `fabric.9` tags stay: a tag is never moved; a fix is
`fabric.10`. Audit rows expired by `fabric.9` do not come back with the revert;
the CSV saved before the roll is their only copy made by this plan.

## Decision log

- 2026-12-28: the ticket asked for a release after `899d34f`; `fabric.8` is
  one, and is live. The release that is still missing is the one that carries
  #32, so this plan cuts `fabric.9`. decided-by: agent (ADR-0080).
- 2026-12-28: `fabric.9` also carries #33 (square-torch), merged on main and
  waiting for "the next fabric release and homelab pin" by its Resolution.
  Releasing main as it stands is the release process; holding #33 back would
  need a revert on main. decided-by: agent (ADR-0080).
- 2026-12-28: relais-fabric PR #21 (the bot's `bump/relais-v0.125.0`, open
  since 2026-12-26) also writes `FABRIC_N` (to 1, with `RELAIS_VERSION`
  `v0.125.0`). It already conflicts with main's bumps since its base, and a
  public-version bump is its own release; it stays as it is, out of this
  plan. decided-by: agent (ADR-0080).

## Verification results

Measured on 2026-12-28:

| check | expected | actual |
|---|---|---|
| `899d34f` and `59c83c1` ancestors of the merge | both | both, of `76be9c3` |
| relais-fabric #34 `CI / conformance` | success | success (head `f128671`) |
| `Build images` on `76be9c3` | `success`, git tag created | run 170802 `success`; `v0.124.0+fabric.9` at `76be9c3` |
| registry, `0.124.0-fabric.9` = `main-76be9c3` = by digest | one digest | `sha256:71702056…d1daf`, 200 on all three (pull credential) |
| rollback image `main-4d303ab` | still pullable | 200, `sha256:ce787a87…` |
| `kubectl kustomize kubernetes/homelab/apps/relais-primary` | 2 image lines, new digest | 2 |
| before the roll: `audit` size, locks on `audit` | small, none | 257 rows, 0 locks (read twice, the second right before the merge) |
| before the roll: export | every row | 257 rows, `~/.local/share/relais-primary-audit/2026-12-28-before-fabric-9.csv` |
| homelab #2672 checks | green | 53 of 53 on `3110e3e`, merged as `e0d0324` |
| roll | Ready within 5 min | Flux applied 19:42; `2/2` Running 12 s after |
| logs | `protocol 1` on 8080 and 8081, no `schema: db error` | both; the operator container printed `waiting for the schema lock`, then served |
| restarts after 10 min | 0 | 0 and 0 at 10 min |
| `audit_kind` | exists | exists |
| `lease`, `fleet_row` | not lower than 11, 0 | 11, 0 |
| expiry | missing rows all > 7 days, count = `expired` lines | 49 missing, youngest 12.9 days; `expired 49 audit rows older than 7 days`; no `pruned`, no `prune … failed` and no `audit expiry failed` line (both containers' logs searched) |
| bearer and operator paths (Codex, carried) | authenticated reads answer | `tick-identity-check.sh` 16 of 16 PASS; operator `fleet_control` 200 in 0.10 s, audited `read` |

Two malformed probes of mine on the operator door (missing `version`, then a
bare body) left audit rows 337 and 338. They are harmless; each expires after 7 days once a newer row of the same (`op`, `outcome`) exists.

## Implementation review

- relais-fabric `13670648b06e`: implementation-review approve, no finding (28k tokens, 23 s).
- homelab `cd46e99ee3e3`, `915a2c71f789`, `463e595fb7ed` (two clean rebases on main):
  implementation-review approve, no finding, each time (27k to 59k tokens, about 24 s);
  platform approve, no finding, each time (23k to 34k tokens, about 20 s).
- `3110e3e` has the same tree as `463e595fb7ed`, pushed again because a
  `yamllint` job failed after 0 s on a runner fault.

<!-- panel: repos=relais,relais-fabric,homelab adds= reviewers=backend,platform body-sha=0680c57d7e10 -->
