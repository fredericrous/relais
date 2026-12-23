# Full reviews: A held event is judged again on request

## backend (sonnet)
Round 1 approve-with-changes (69k, 78 s): older tick binary drops the mark (high, accepted: rearm and one pass with the merged build); refuse a mark no pass would remake (high, rejected: rearm would rebuild launch rows and branch tips; the pass drops and says it instead); claim left behind by a failed launch (high, accepted); `drive::decide` cannot tell alive from finished (low, accepted).
Round 2 approve (60k, 104 s): draw the drop path (low, carried: picture left as is); repeat both live commands when an old tick ran in between (low, carried).

## lang:rust (sonnet)
Round 1 approve-with-changes (65k, 85 s): live step (high), `event_run_busy` gate, `Err` path, report a mark with no event, two missing tests: all accepted.
Round 2 approve-with-changes (58k, 92 s): the mark drop writes the store itself and a dry run does not (medium, carried); test the refusal hint (low, carried).

## tui (sonnet)
Round 1 approve-with-changes (36k, 50 s): full store name (high, rejected: `--rerun` takes the map's slug and prints it); next commands on refusals, dry-run and busy output, run-cap wording and `(re-armed)`, help and hint: accepted.
Round 2 approve-with-changes (33k, 41 s): the hint prints the map slug and `--dir` (medium, carried); assert the printed lines (low, carried).

## unix (sonnet)
Round 1 approve-with-changes (57k, 83 s): claim release (high), `Err` path, store by `repo_key`, `--json` and dry-run output: all accepted.
Round 2 approve (42k, 58 s).

## codex (gpt, high effort)
approve, no findings.
