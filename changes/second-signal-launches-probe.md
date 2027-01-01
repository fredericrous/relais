A second Ctrl-C (or SIGTERM) while `programme reap` runs its `programme
launches` probe no longer ends greenlift before the probe's processes are
killed. The same holds for the reap of a drive tick.
