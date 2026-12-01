# Full reviews: decisions built from resolutions

Round 1: backend, lang:rust, tui, unix, all approve-with-changes. Round 2: lang:rust approve; backend, tui, unix approve-with-changes with medium or low findings only, carried into implementation:

- tui: cut the whole line to 80 columns (gist floor 20) ending `...`; apply the same cut and control-character cleaning to map note lines; test ESC/CSI, `(no gist)`, omitted section.
- unix: `show | head -1` over 64 KiB leaves stderr empty, exit code asserted; each control character becomes one space; `map_notes` is an array of strings.
- backend: id order numeric after the letters (`t2` before `t10`); the skill's minimum release number matches `CHANGELOG.md`.
- lang:rust: `--json` gist is trimmed but not cut, collapsed or cleaned.
