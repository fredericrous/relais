---
status: approved
branch: prog/follow-ups/f161-parallel-folds-renumber-into-duplicates
repos: [relais]
ticket: relais:follow-ups/f161-parallel-folds-renumber-into-duplicates
---
# A second fold of one ticket id fails CI before it merges

## Picture

```
fold A adds f200-a.md   fold B adds f200-b.md   (different files: no git conflict)
PR A merges -> main has f200-a
PR B CI runs on merge(B, main) -> programme check: "id f200 is also used by" -> red
```

## Phases

### Phase 1: gate the duplicates in CI

- `scripts/check-programmes.sh`: runs `relais programme check --no-fetch` on each map under `docs/programmes` and fails on the `is also used by` problems only (the `repos` checks depend on the machine).
- `.github/workflows/ci.yaml`: a `programmes` job builds relais and runs the script. A pull request's checkout is its merge result with main, so both copies are present; a push to main runs it too.
- Verify: the script exits 0 on main, and 1 once a second `f161-*.md` is added.

## Code review

- relais: none — a CI shell script and a workflow job, no command-line surface
