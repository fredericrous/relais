A ticket whose session ended without merging (a `HELD`, a crash, a spent run
budget) and left work on its `prog/` branch starts again at the next drive pass
with a free place, ahead of the factory lane, with no model run first. It does
so once: a second hold is judged, and a `HELD` that names the person, a wait, a
rework or a preview always is. The pass says `salvage <id>: …` and appends
`ticket_salvaged` to `events.jsonl`. The restarted session's brief names the
earlier session's answer.
