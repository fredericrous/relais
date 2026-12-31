When a drive's takeover claim reached its wall after the primary granted it but
before it cleared the old session from the ticket's row, the pass's release left
the row naming that session with no hold, which kept the ticket off every node.
The drive now clears the old session under the claim's own grant before it
releases it, and says `taken over from <node> (<session>)`. When that clear is
refused (`was not taken over: the row still names <node> (<session>): the clear
could not be finished: <error>`) or does not answer (`may have been taken over
from <node> (<session>): the clear did not answer`), the pass keeps the hold, so
it lapses and the row opens to a takeover again. A takeover claim whose own
clear fails now keeps its hold the same way instead of giving it back.
