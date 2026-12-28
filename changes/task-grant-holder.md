Under a task grant (`shared_state = "external"` and `GREENLIFT_TASK_SCOPE` set),
ticket holds, coordinator seats and unmanaged spend booking are now held as
`task:<scope>`, and greenlift never releases the ticket hold: the launcher or the
TTL ends it. Without the variable nothing changes.
