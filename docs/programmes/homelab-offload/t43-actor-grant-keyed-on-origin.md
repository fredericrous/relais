+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais", "homelab"]
+++
# A relais run's grant survives adding `origin` in an actor

## Question

relais keys a run's permission on the repository's `origin` URL. In an Agent Substrate actor the seed repository had no `origin`, so the grant baked into the image was lost once `origin` was added (an-t42), and no relais run happened there. Either bake the grant with `origin` set, or key it so that adding `origin` keeps it.

## Look at

- t02's Resolution (`t02-remote-launcher.md`), follow-up 1.
- an-t41 and an-t42 in the homelab repository (`docs/programmes/agents-many-nodes/`).

## Answer looks like

The chosen keying, with a test that adds `origin` after the grant and still runs, and the an-t48 image change if the grant is baked instead.

## Resolution

gist: bake the grant with `origin` set (an-t48 image); relais keeps keying on `origin`.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/homelab-offload/t43-actor-grant-keyed-on-origin.md

The keying stays: a repository is named by its `origin` URL, so a changed remote is reviewed again (P2). Keying so that adding `origin` keeps a directory-keyed grant would let any later `git remote add origin <url>` inherit a review made for a directory, and needs a second identity through every `repo::identity` caller. `greenlift-verify` now pins it: a key made before `origin` exists differs from the one after, and the key made with `origin` set is equal from every worktree (`every_worktree_of_one_repository_has_the_repositorys_identity`).

Follow-up (homelab, not filed here): the an-t48 image sets `origin` to the actor's real URL before it writes the grant, so an-t42's later step must `git remote set-url` (or skip `add`: `git remote add` fails when `origin` exists). The baked URL must equal `git remote get-url origin` in the actor byte for byte, or the key differs. The homelab repository's agents-many-nodes programme owns it as the an-t48 image change; it is blocked on nothing here.
