+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Filing checks for an existing ticket before it adds one

## Question

Ticket ids are unique now (f268, `programme new-ticket`), but nothing stops the same problem being filed twice under two ids, or a ticket being filed for work an active plan already owns. On 2026-12-23 greengate follow-up f96 (behind-base rebase rounds) was filed by hand without a search; a search afterwards found the active plan `2026-12-18-land-refuses-branch-behind-base.md`, which owns the refusal f96 measures, and another plan that had already ruled on a merge queue. Nothing merges or links duplicates once they exist either.

Today only these are guarded: a duplicate id (`programme check --with-ref`, CI `programmes (ticket ids are unique)`), two sessions filing the same inbox line (the handoff takes the inbox with an atomic `mv`), and one exact line, the red-main line merge-when-green files (`grep -qxF`).

Which of these, alone or together, stops a duplicate without blocking a real new ticket?

1. **A search before filing.** The worktree-task handoff, the programme skill's filing steps and the fold brief search the open tickets and active plans of the target repository for the line's key terms, and link or fold the line into what they find instead of filing it. This is an instruction change.
2. **A `new-ticket` or `programme check` note.** It names open tickets in the same map whose titles are close to the new one, as a stderr note that never changes the exit code, as the missing-attributes note does.
3. **Exact-text dedupe on every inbox append.** The red-main check, applied to every line, so the same line appended twice is kept once.

## Look at

- `programme new-ticket` (`NewTicketCli`, `crates/relais/src/cli/mod.rs`) and the `programme check` note path (`programme/check.rs`).
- Every place that files a ticket: the programme skill's filing text (`claude-plugin/skills/programme/SKILL.md`), the fold brief in `crates/greenlift-programme/src/programme/drive.rs`, and the inbox filing in the worktree-task skill's Handoff (`~/.claude/skills/worktree-task/SKILL.md`, outside this repository).
- The red-main inbox dedupe in the merge-when-green skill (R&D branch, `grep -qxF`).
- `beige-pear-file-inbox-lines-as-tickets` (`docs/programmes/follow-ups/beige-pear-file-inbox-lines-as-tickets.md`): the `programme file-inbox` verb, where options 1 (search before filing) and 3 (inbox dedupe) would live.
- greengate f96 and its PR greenharness/greengate#839: the case that started this.

## Answer looks like

The option or options kept and why, with how often the duplicates they catch happen: count open tickets across the follow-ups maps whose titles name the same problem, and active plans that an open ticket duplicates. Then the change: instruction text, a note with a test that names a close title and stays quiet on an unrelated one, or the inbox append.

## Done when

The count is on record and each kept option has landed with its test, or every option is dropped with the numbers that justify it.
