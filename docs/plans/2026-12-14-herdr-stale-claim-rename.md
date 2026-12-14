---
status: approved
branch: prog/follow-ups/f175-herdr-stale-claim-read-twice
repos: [relais]
ticket: relais:follow-ups/f175-herdr-stale-claim-read-twice
---
# A take claims a stale leftover by a marker before reading it

## Picture

```
 before: take A and take B both read taking.T.P (stale), both open a pane
 after:  each creates taking.T.P.claim (create_new); one wins, the loser
         fails and reads nothing
```

## Plan

1. In `take_pending_with`, collect the stale `.taking.*` paths first, then
   claim each other-take leftover by creating `<leftover>.claim` with `create_new`
   (one winner on every platform; a rename of an open path can succeed twice on
   Windows, as CI showed) and read only a file whose marker this take made; the
   marker goes after the read, or once 5 min old if a take crashed. A failed
   create skips the file. The take's
   own claim is read as before. A file stays until read, so nothing is lost.
2. Test: two takes (two threads released by a barrier, 50 rounds) over one
   stale leftover read its entry exactly once in total; plus a sequential test
   that a leftover and its marker are gone after a take.

## Code review

backend
