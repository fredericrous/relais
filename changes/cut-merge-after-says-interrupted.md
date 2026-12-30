A Ctrl-C or SIGTERM while a stranded pass reads a `merge-after:` pull request
now says `interrupted`, not that the `merge-after:` read failed. A probe command
that cannot run now says why as a sentence, such as `spawn: No such file or
directory (os error 2)`.
