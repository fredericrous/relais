A second Ctrl-C (or SIGTERM) while a `git` of the programme load is running no
longer ends greenlift before that `git` is dead. A load's fetch is then killed
without its 2 s grace. After one signal, a failed fetch's stderr is waited for at
most 2 s.
