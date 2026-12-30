A Ctrl-C or SIGTERM while a live `greenlift programme drive` or stranded pass
waits on a hung read of origin (`git fetch`, `ls-remote`, `remote get-url`,
`gh pr view` or `list`, `gh run list`, a Forgejo `curl`) now ends that read
within about a second, with exit 130 or 143 and nothing left running. Before,
the pass waited until the read timed out and counted that as a failure. The
step the read belonged to waits for the next pass: no failed push, fetch or ship is
recorded, and no `HELD` event is made. Commands that change something
(`greengate land` and `ship`, `gh pr create`, `gh run rerun`, `git rebase`)
still run to their end.
