+++
type = "grilling"
mode = "hitl"
status = "closed"
blocked_by = []
+++
# Where lessons are stored

## Question

Lessons now carry a symptom or a typed finding, blob-pinned paths,
evidence and a retirement tombstone (t02, t04, t05, t07). Do they live in
the relais ledger, per machine, or in a file committed to the repository,
shared by every machine and the homelab agent pods but reviewed like code?

## Resolution

gist: lessons live in the relais ledger, per machine; no committed lesson file

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/run-lessons/t10-lesson-storage.md

- **Store:** the relais ledger, one table of lessons beside the findings
  table (t02), keyed by repository. Not a file in the repository.
- **Why:** a lesson is mutable state, not prose. It holds blob pins that go
  stale (t04), hit and session counts that feed promotion (t09), and a
  retirement tombstone (t07) set by command or by contrary outcomes. A
  committed file would need a pull request per lesson and per hit, would
  conflict between sibling sessions, and would be review overhead for a
  claim that retires itself within days. Lasting claims already have a
  reviewed home: a promotion candidate goes to the inbox and becomes a
  greenbelay rule or ADR by hand (t09, t07).
- **Siblings:** "any session" (map notes) means any session on this
  machine's ledger, which is how every relais run is dispatched today.
- **Cost accepted:** a lesson found on one machine is not seen on another,
  nor by homelab agent pods. This is not a gap in the destination (a
  repository's runs on one ledger).
- **Fog (for the driver to file):** an optional export/import of lessons as a
  committed file, if cross-machine sharing proves needed after the
  after-count.
