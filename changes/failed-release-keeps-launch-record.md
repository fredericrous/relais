A `greenlift programme launch` that stops before its session starts and fails to
release the new session's claim now keeps that session's launch record and says
the release could not be confirmed, with the command that releases it. The retry
`greenlift programme release` prints on a lock timeout keeps `--session`.
