With a shared primary, a tick whose running session finds its ticket's row
naming another node's session now gives its lease back. It used to extend that
lease on every pass, which kept the other session from renewing.
