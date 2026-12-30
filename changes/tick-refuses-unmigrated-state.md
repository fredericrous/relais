`greenlift programme tick` and `greenlift programme drive`, `--dry-run`
included, now refuse the whole pass with exit 3, before writing any state, when
a relais state directory that was not migrated stands beside the default
greenlift one and `GREENLIFT_STATE_DIR` is not set. Run `greenlift migrate
--dry-run`. `doctor`'s `tick` line says so instead of advising a restart, and
`migrate` sets aside a `watch/` that is empty or holds only launchd's
`launchd.err`. A refused `tick` still empties that log past 1 MiB.
