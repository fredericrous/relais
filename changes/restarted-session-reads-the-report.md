A restarted ticket session's brief now carries the end of the earlier
session's answer, with control characters removed and known secret shapes
redacted, and tells it to continue from the `prog/` branch and finish the
ticket's own steps instead of starting again. A step that still needs the
person, a secret, sudo or a physical step stays `HELD`.
