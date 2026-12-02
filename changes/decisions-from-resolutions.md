A ticket closure no longer edits the map's `## Decisions so far`, so sibling
closures stop conflicting there. `relais programme check` no longer asks for a
`(<id>.md)` line for a closed ticket (it still asks for its `## Resolution`),
and `relais programme show` ends with a `Decisions` section built from the
closed tickets' Resolutions: the `gist: <line>` line, else the first line after
`decided-by:`. `show --json` gains `decisions` and `map_notes`. Hand-written
lines stay valid and are listed under Map notes. A repository on relais v0.99.0
or older still needs the line.
