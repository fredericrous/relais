A first Ctrl-C (or SIGTERM) during `greenlift programme stranded`'s board fetch
no longer kills `git` at once: it gets SIGTERM and up to 1 s to remove its ref
locks, so the next `git fetch` in that checkout no longer fails with "cannot
lock ref" (though a SIGTERM or SIGINT during git's ref writes can leave a
0-byte lock, and on SIGKILL it removes none). A `git` still running after that second, a second signal during it,
or the fetch's 2 min limit still kill it and can still leave a lock.
