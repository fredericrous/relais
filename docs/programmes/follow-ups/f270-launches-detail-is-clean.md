+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A `launches` row carries one clean reason

## Question

`relais programme launches follow-ups` on 2026-12-18 printed details such as `HELD HELD PR #1138 open, not merged: … · cd /Users/… && claude --resume <id>` and `DONE DONE https://…`: the report word twice, the resume command appended to the reason, and older rows cut mid-sentence with `…`.

Should the detail hold the report line once and whole, with the resume command in its own column or only in `--json`?

## Look at

- The `launches` listing code and where the launch record stores the report line.

## Answer looks like

A test on a record whose report is `HELD <reason>`: the row shows `held` and the reason once, untruncated, and `--json` carries the resume command as its own field.
