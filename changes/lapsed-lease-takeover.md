Under a shared primary, a tick launch's lease that lapses (30 minutes with no
renewal) is taken over by a peer that can run the ticket, and the old session
is fenced: the drive stops it with SIGTERM (or warns, when it has a terminal),
the plugin denies its tool calls once `greenlift native lease-fence` answers
26 or 27, its report is refused and its branch is not pushed. The stranded
pass no longer rebases a `prog/` branch under a shared primary, so no step
force-pushes one. A hand launch's lease is left alone for 8 hours.
