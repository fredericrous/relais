+++
type = "grilling"
mode = "hitl"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Ticket agents are independent sessions

## Question

Do the ticket agents of a driver stay subagents of the driver, or become independent sessions the driver launches and watches?

## Resolution

Independent sessions: pods once agents-many-nodes lands, headless local sessions until then. The driver can then clear freely and capacity grows with the cluster. Decided by the person, 2026-12-01.
