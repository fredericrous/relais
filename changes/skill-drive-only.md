The `programme` skill describes only the driver (drive-only t06, ADR-0092).
The single-ticket steps and the one-ticket `next:` prompt are gone: a request
to work a ticket, say what is next or resume a programme drives the
programme, and every resume line reads `resume <repo> <slug> drive: <ticket
ids>`. The driver starts each claimed ticket with `relais programme launch`
as its own session instead of a background subagent, starts every ready
ticket its capacity allows, and reads the launcher's exit codes. Research,
grilling and prototype sessions land their own Resolution.
