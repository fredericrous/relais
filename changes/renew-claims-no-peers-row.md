With a shared primary, a tick whose session lost its ticket to another node no
longer claims and gives back that row on each later pass. The other node's
session could renew in that moment and be told `lease lost` once.
