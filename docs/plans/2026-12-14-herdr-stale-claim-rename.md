---
status: approved
branch: prog/follow-ups/f175-herdr-stale-claim-read-twice
repos: [relais]
ticket: relais:follow-ups/f175-herdr-stale-claim-read-twice
---
# A take claims a stale leftover by rename before reading it

## Picture

```
 before: take A and take B both read taking.T.P (stale), both open a pane
 after:  each renames taking.T.P -> its own name; one rename wins, the loser
         gets ENOENT and reads nothing
```

## Plan

1. In `take_pending_with`, collect the stale `.taking.*` paths first, then
   rename each other-take leftover to `<mine>.<n>` and read only a file the
   rename moved. A failed rename (another take won) skips the file. The take's
   own claim is read as before. A crash between rename and read leaves a file
   with a fresh claim time, read again after 5 min, so nothing is lost.
2. Test: two takes (two threads released by a barrier, 50 rounds) over one
   stale leftover read its entry exactly once in total; plus a sequential test
   that a leftover is renamed away and removed.

## Code review

backend
