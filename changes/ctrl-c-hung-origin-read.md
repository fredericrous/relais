A Ctrl-C during `greenlift programme drive --all` while the checkouts'
listing or a `held_on` resolution waits on a hung `git remote get-url origin`
now ends the drive within a second, with exit 130 and no `git`
left running, dry run included. Before, a real drive waited out the read's
20 s wall per hung checkout, and a dry run died at once and left that git
running. A dry run cut by SIGINT or SIGTERM now exits 130 or 143 instead of
dying of the signal; what it printed on stdout may then be partial (`[]` with
`--all --format json`), which only the exit code and a stderr line mark: a cut
drive prints `greenlift: interrupted; nothing more was started` on stderr. A
fetch a signal ended is no longer reported as a failed fetch; a lock it left
is still named, and so is a fetch that failed by itself.
