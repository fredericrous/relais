---
status: done
branch: prog/homelab-offload/t43-actor-grant-keyed-on-origin
repos: [relais, homelab]
ticket: relais:homelab-offload/t43-actor-grant-keyed-on-origin
---
# A relais run's grant survives adding `origin` in an actor

## Goal

An Agent Substrate actor's baked trust grant must still admit a run after the
seed repository gains an `origin` (an-t42). Choose: key the grant so adding
`origin` keeps it, or bake it with `origin` set.

## Decision

Bake the grant with `origin` set; keep the keying. The identity is the
`origin` URL so a repository whose remote changes is re-reviewed (P2). A
fallback to a directory-keyed grant would let any later `git remote add origin
<anything>` inherit a grant reviewed for a directory, and would thread a
second identity through ten callers of `repo::identity`. The an-t48 image
(homelab) sets `origin` to the actor's real URL before the grant is written.

## Steps

1. Pin the keying with a test in `greenlift-verify/src/repo.rs`: a key made
   before `origin` exists differs from the one after, and the key made with
   `origin` set is the same from every worktree.
2. The ticket's Resolution names the an-t48 change as a homelab follow-up: the image sets `origin`, and an-t42 uses `git remote set-url` (or skips `add`), since `git remote add` fails when `origin` exists. The URL must equal what `git remote get-url origin` returns, byte for byte.

## Verification

`cargo test -p greenlift-verify repo::` runs `every_worktree_of_one_repository_has_the_repositorys_identity`; it passes (ok, 311.6 s), and its new assertion fails if `grant_key` ignored the identity. The same-key-from-every-worktree half was already asserted there.

## Code review

backend
