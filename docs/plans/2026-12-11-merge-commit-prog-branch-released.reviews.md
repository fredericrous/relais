# Full reviews (reference): merge-commit prog branch released

Round 1, all four seats `approve-with-changes` (sonnet):

- backend (19k tokens, 24 s): 1 low, narrow the `holds-until:` marker — accepted; 2 low, state the cost — accepted; 3 low, shallow-clone check — rejected: the parse rule reads an empty parent line as not merged.
- lang:rust (19k, 28 s): 1 medium, rewrite the doc comment and the marker — accepted; 2 medium, test main advancing after the merge — accepted; 3 low, parse with `lines().last()` and `split_whitespace().next()` — accepted; 4 low, the call goes through `answered(...)` — accepted.
- tui (13k, 13 s): 1 medium, SPEC and changelog state the fast-forward limit and the release command — accepted; 2 low, a stderr warning on a git failure — rejected: f77's case is silent through the same helper, and a line per ref on every listing is a separate change; 3 low, the pilot compares output and exit status — accepted.
- unix (14k, 22 s): 1 medium, unbounded output — accepted as read whole and measured; 2 low, `--end-of-options` — rejected: both names are full `refs/...` refnames (commit ids after the codex fix); 3 low, main advances around the merge — accepted.

Round 2, all four `approve`. Codex (high effort): `approve-with-changes`, 1 high — a branch that moves between the ahead check and the first-parent walk could mix two tips and read as merged; applied (refs pinned to commit ids for one listing). Its interleaving regression through a command seam was not taken: the pinning holds by construction. All four seats re-ran on the final body: `approve`.

Carried into implementation:

- lang:rust, tui (low): the timing pilot states a pass bound (`frontier` under 1 s, or within 2x of the pre-change build).
- unix (low): the SPEC and changelog say to delete a fast-forwarded branch only once its work has landed.
- lang:rust (low): `branch_tips` splits its line into three fields; the base resolves with `rev-parse --verify <base>^{commit}` through `answered(...)`.
- unix (low): a case with no `origin/<default>`: every `prog/` branch keeps its ticket, stderr stays empty, the exit status is unchanged.
- unix (low): `%(objectname)` of an annotated tag would not be a commit; `prog/` refs are branches.
