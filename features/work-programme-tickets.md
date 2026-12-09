---
id: work-programme-tickets
code:
  - crates/relais/src/programme/
  - crates/relais/src/cli/programme.rs
  - crates/relais/src/cli/programme/
  - crates/relais/src/hook/resume.rs
  - claude-plugin/hooks/programme.ts
  - claude-plugin/hooks/map.ts
  - claude-plugin/skills/programme/
---
# Work the tickets of a programme map

## Scenarios

### cli:relais programme list

**Trigger.** A person lists the programme maps under a root.
**Outcome.** The programme maps under the root are listed.

### cli:relais programme frontier

**Trigger.** A person lists the open tickets whose blockers are closed.
**Outcome.** The open tickets whose blockers are closed are listed.

### cli:relais programme show

**Trigger.** A person reads the destination, counts and blocked tickets of a programme.
**Outcome.** The destination, counts and blocked tickets are shown.

### cli:relais programme check

**Trigger.** A person asks for every problem in a map and its tickets.
**Outcome.** Every problem in the map and its tickets is reported with its file and line.

### cli:relais programme claim

**Trigger.** A session takes a ticket as work.
**Outcome.** The ticket is recorded as held by the session.

### cli:relais programme release

**Trigger.** A session deletes its claim on a ticket.
**Outcome.** The session's claim on the ticket is deleted.

### cli:relais programme session

**Trigger.** A caller asks which ticket a session holds and the standings of its programme.
**Outcome.** The session's ticket and its programme's standings are shown.

### cli:relais programme next

**Trigger.** A caller asks for the next ticket to hand off to.
**Outcome.** The next ticket to hand off to is named.

### cli:relais programme launch

**Trigger.** A driver starts a ticket it claimed as an independent session and waits for its report.
**Outcome.** The ticket's claim passes to a new session working the ticket, and its report line is printed when it ends.

### cli:relais programme launches

**Trigger.** A driver lists the sessions started on a programme's tickets and what each is now.
**Outcome.** Each ticket's newest launched session is listed with its state, and with prune the finished launch records are deleted.

### cli:relais programme wait

**Trigger.** A driver waits for a session another driver started on a ticket.
**Outcome.** The session's report line is printed when it ends, and a claim it still holds is released.

### cli:relais programme watch

**Trigger.** A driver asks which sessions holding a programme's claims are alive, silent, dead or ended.
**Outcome.** Each session is shown with its state, and on request a dead session's claims are freed.

### cli:relais programme capacity

**Trigger.** A driver asks how many ready tickets it may start now.
**Outcome.** The number of tickets it may start is printed, from the host's free slots less the tickets in flight.

### hook:relais hook SessionStart

**Trigger.** A session starts empty and is told the ready tickets, or continues and its claims are refreshed.
**Outcome.** The session is told the ready tickets, or its claims are refreshed.

### hook:relais hook SessionEnd

**Trigger.** A session ends and its claims are handed off or dropped.
**Outcome.** The session's claims are handed off or dropped.

### plugin:session.start

**Trigger.** A session starts and the plugin reads the programme the session holds.
**Outcome.** The session's programme view is loaded.

### plugin:session.end

**Trigger.** A session ends and its programme view is dropped.
**Outcome.** The session's programme view is dropped.

### plugin:classic.SessionStart

**Trigger.** A session continues after clear, resume or fork and its programme is read again.
**Outcome.** The programme view is read again.

### plugin:tool.call Bash|edit tools

**Trigger.** A Bash command names a programme command and the view is read again.
**Outcome.** The programme view is read again.

### plugin:ui.render Pane

**Trigger.** Claude Code draws the pane and the programme window is drawn in it.
**Outcome.** The programme window is drawn in the pane.

## Rules

- Only open tickets whose blockers are closed, and that no branch or claim holds, are on the frontier.
- A ticket a session claims is not offered to another session while the claim holds; a claim lapses unless refreshed.
- Releasing a claim deletes it, and only the session that holds it can release it.
- A cleared session's claims are handed off or dropped, never left held.
- A launched ticket session holds the ticket's claim, and keeps it when the launcher stops waiting.
- A launch on a paused map starts nothing and releases only the driver's own claim on the ticket.
- A dead session's claims are freed only on request, as its SessionEnd would.
- The check lists every problem in a map and its tickets, each with its file.
- A session started empty is told the ready tickets.
- A programme map that does not follow the layout is reported, never silently read.

## Notes

Query programme maps, claim and release their tickets for a session, hand off after a clear, and show the session its programme.

After, per Scenario (the source of `depends_on`):

- `cli:relais programme list`: -
- `cli:relais programme frontier`: -
- `cli:relais programme show`: -
- `cli:relais programme check`: -
- `cli:relais programme claim`: -
- `cli:relais programme release`: -
- `cli:relais programme session`: -
- `cli:relais programme next`: -
- `cli:relais programme launch`: -
- `cli:relais programme launches`: -
- `cli:relais programme wait`: -
- `cli:relais programme watch`: -
- `cli:relais programme capacity`: -
- `hook:relais hook SessionStart`: -
- `hook:relais hook SessionEnd`: -
- `plugin:session.start`: -
- `plugin:session.end`: -
- `plugin:classic.SessionStart`: -
- `plugin:tool.call Bash|edit tools`: -
- `plugin:ui.render Pane`: -
