---
status: approved
branch: prog/follow-ups/f142-herdr-take-pending-loses-concurrent-entry
repos: [relais]
ticket: relais:follow-ups/f142-herdr-take-pending-loses-concurrent-entry
---
# take_pending claims the queue by rename

## Picture

```
 before: read herdr-pending ... (append lands here, lost) ... remove
 after:  rename herdr-pending -> herdr-pending.taking, read that, remove it
         an append after the rename creates a fresh herdr-pending
```

## Plan

1. `take_pending` renames `herdr-pending` to a per-process `herdr-pending.taking.<pid>`, reads
   the renamed file and removes it. An entry appended after the rename lands
   in a new queue file and is taken by the next tick. A `.taking.*` file left
   by a crash is read first, so no entry is stranded.
2. Residual window, accepted: an append that opened the file before the
   rename and writes after our read (one `writeln`, microseconds) still goes
   to the renamed inode. A lock would close it but would make the append
   block or fail a launch for a viewer; the ticket allows rename.
3. Tests: an append between the claim and the read (seam
   `take_pending_with`) survives for the next take; a crashed take's file is
   read with the queue.

## Code review

backend
