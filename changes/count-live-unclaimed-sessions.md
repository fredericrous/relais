A launched session now takes a host place while its process lives, even when its
claim is gone, so the host no longer runs above its session cap. `greenlift
programme watch` lists such a session with a `ticket closed` or `no claim` mark
and only lists it. Every text row of `watch` gains one field for that mark (`-`
on other rows), and `--json` rows of a marked session gain `mark`. `host full`
now points to `greenlift programme watch --all`. A plain `watch` skips a launch
record that does not read and says so; `--end-dead` and `--resume` still stop on
it.
