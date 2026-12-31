A drive launch that fails to start now counts as a hold on its ticket, beside
the holds of its sessions. A launch that always fails is tried three times
(`HOLD_CAP`), then the ticket bounces: it leaves the ready list, one
`ticket_bounced` page names each `launch failed: <why>` reason, and
`greenlift programme rearm <slug> --held --ticket <id>` lets it start again.
It used to be tried at every pass, forever. A refused launch (no place, the kill
switch, a paused map) and an interrupted one are not counted.
