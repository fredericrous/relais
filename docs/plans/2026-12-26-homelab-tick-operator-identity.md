---
status: done
branch: prog/fleet-orchestrator/tough-jar-the-homelab-tick-has-an-operator-identity-on-the
repos: [relais, relais-fabric, homelab]
adrs: [ADR-0122]
ticket: relais:fleet-orchestrator/tough-jar-the-homelab-tick-has-an-operator-identity-on-the
plan-id: p-01MASF1VZBSQDY219KFT7TW5PF
---
# Homelab tick operator identity

## Review panel
👉 **Decide:** none — approve if a listed ServiceAccount token, bound to a pod, may be an operator.
📍 relais, relais-fabric, homelab · 4 phases · next: Phase 2 (relais-fabric). Panel: backend, lang:rust, platform, tui, unix, architect, po (sonnet-5-6), codex.
**Changed by review:** inert per-run sentinel values and own-only cleanup; an 86400 s token; revocation by SQL.
**Verdicts:** 5 approve-with-changes, 2 approve, codex approve-with-changes; 13 carried; words 1017 → 1354 (×1.33, fixes of wrong statements).
📄 Full reviews: [reviews](2026-12-26-homelab-tick-operator-identity.reviews.md)

## Picture

```
 relais namespace               relais-primary namespace
 ----------------               ------------------------
 tick pod, SA relais-tick       primary :8080 (bearer)
 projected token,      ------>  TokenReview: user, aud, pod-uid
 aud relais-primary              user == SERVICE_ACCOUNT -> task grant
 RELAIS_PRIMARY_TOKEN_FILE       user in `operator` table,
                                 system:serviceaccount:... -> operator
                                 anything else -> 401
```

The tick's pod token reaches the primary's bearer port, and the primary
reads its ServiceAccount as an operator because the `operator` table names it.

## Goal

The homelab tick (zigzag-horse, in the `relais` namespace) must send
ADR-0122's node-level calls to relais-primary: `beat_node`,
`record_day_spend`, `fleet_control` and `swap_fleet_control`, which the primary
takes only from an operator. Today the only operator is the Mac's certificate
(an-t151); an-t152 grants only task principals. This plan gives the tick an
operator identity, so homey-quill and icy-deer can switch the homelab node to
`shared_state = "external"`.

## Non-goals

- Deploying the tick itself, its other credentials or its state (zigzag-horse).
- Calling these operations from relais (homey-quill, icy-deer).
- Actor JWTs, `RegisterGrant` on the wire, or keying task grants by actor
  (an-t152).
- Any change to the Mac's operator door at 8081.

## Behaviour

- **The identity** is a ServiceAccount, `relais-tick` in the `relais`
  namespace, with `automountServiceAccountToken: false`. Its pod mounts one
  projected token with audience `relais-primary` (an expiry of 86400 s, which the
  kubelet renews), and points `RELAIS_PRIMARY_TOKEN_FILE` at it. The fabric
  client already sends that file as `Authorization: Bearer`. It re-reads the
  file only at each start. The kubelet rotates at 80% of the expiry, so a
  process has at least about 4.8 h of token and must end within that.
  zigzag-horse's tick runs one relais process per pass, which meets that.
- **The primary's acceptance**: on the bearer path, after TokenReview says the
  token is authenticated and carries audience `relais-primary`:
  1. a username equal to `SERVICE_ACCOUNT` keeps today's task-grant path,
     unchanged;
  2. a username that starts with `system:serviceaccount:` and is a row of the
     existing `operator` table, from a token bound to a pod (`pod-uid` present),
     is `Principal::Operator(<username>)`. Its holder is
     `operator:system:serviceaccount:relais:relais-tick`;
  3. the same username without a pod binding is 401 ("token is not bound to a
     pod");
  4. any other username is 401, as today.

  The reply stays `unauthenticated` or `forbidden`; the primary's stderr gets
  one line per refusal with its reason, never the token:
  `relais-primary: refused 401: <reason>`.
- **The two namespaces of `operator` rows cannot collide.** A client certificate
  subject is a DN (`CN=…`). A `ClientCert` credential whose subject starts with
  `system:serviceaccount:` is refused with 403, so an operator row for a
  ServiceAccount is never satisfied by a certificate.
- **The operator row** is one line, `system:serviceaccount:relais:relais-tick`,
  in homelab's `apps/relais-primary/operators.txt`. The existing seed Job inserts
  it; the ConfigMap's hash suffix changes the Job, so Flux recreates it
  (`kustomize.toolkit.fluxcd.io/force`).
- **Network**: the primary's NetworkPolicy already admits 8080 from any pod, and
  the `relais` namespace has no NetworkPolicy. Nothing changes there.
- **A task principal stays refused**: a task with a live grant sending any of
  the four gets 403, as today.

## Stock option

The one new file is the check script, built of stock parts (`kubectl run`,
busybox `wget`). none, because no stock tool sends a relais wire call with a
pod's own projected token.

## Phases

- [x] Phase 1 (relais): this plan, then the ticket's Resolution
  (`docs/programmes/fleet-orchestrator/tough-jar-the-homelab-tick-has-an-operator-identity-on-the.md`),
  which names the tick's settings for zigzag-horse: the ServiceAccount, the
  projected volume, `RELAIS_PRIMARY_URL` and `RELAIS_PRIMARY_TOKEN_FILE`.
- [x] Phase 2 (relais-fabric): operator ServiceAccounts on the bearer path:
  `crates/primary/src/auth.rs`, `crates/primary/tests/auth.rs`,
  `crates/primary/tests/fleet.rs`, `crates/primary/src/http.rs` (the refusal line), `README.md` (the caller section), the doc comments in
  `crates/primary/src/main.rs` and `auth.rs`, `FABRIC_N`
  (2 → 3, which releases `v0.124.0+fabric.3`). Merged with CI green, then the
  build's `main-<sha7>` digest is read from the registry.
- [x] Phase 3 (homelab): `kubernetes/homelab/tenants/relais-namespace.yaml`
  (the `relais-tick` ServiceAccount, and the namespace comment that says no pod
  runs there),
  `kubernetes/homelab/apps/relais-primary/operators.txt` (its row),
  `kubernetes/homelab/apps/relais-primary/deployment.yaml` (both containers
  pinned to phase 2's digest), and the check
  `scripts/relais-primary/tick-identity-check.sh`. Merged, reconciled, then
  the live check below.
- [x] Phase 4 (relais): the live check's output goes in the ticket's
  Resolution
  (`docs/programmes/fleet-orchestrator/tough-jar-the-homelab-tick-has-an-operator-identity-on-the.md`),
  and this plan closes (`docs/plans/2026-12-26-homelab-tick-operator-identity.md`).

## Code review

- relais: none — docs only: a plan and a ticket
- relais-fabric: backend, lang:rust (unix, tui left out: no command line; architect left out: one more branch of an existing verifier)
- homelab: platform (backend, lang:rust left out: manifests and a shell check)

## Verification

- Phase 2: `cargo test -p relais-primary` on a throwaway Postgres. Tests: an
  operator ServiceAccount token bound to a pod → `operator:<username>`; the same
  token unbound → 401; a ServiceAccount absent from `operator` → 401; a wrong
  audience → 401; a certificate whose subject is a `system:serviceaccount:…` row of
  `operator` (seeded by the test, else today's code already passes) →
  403; `SERVICE_ACCOUNT` also listed in `operator` → still the task principal.
  Through `serve`: the operator ServiceAccount's `beat_node`,
  `record_day_spend`, `fleet_control` and `swap_fleet_control` → 200; a task with a live grant sending
  the same four calls → 403.
- Phase 3: `kustomize build kubernetes/homelab/apps/relais-primary` and
  `kubernetes/homelab/tenants` render. After the reconcile, the primary's pod is
  Ready with 0 restarts and the `operator` table holds the new row.
- Live (the ticket's Answer): `tick-identity-check.sh` starts a throwaway pod in
  `relais` as `relais-tick` (busybox, restricted pod security, a projected
  token). From inside it, `beat_node`, `record_day_spend`, `fleet_control` and
  `swap_fleet_control` against `http://relais-primary.relais-primary.svc:8080/v1`
  → 200. Inert values: node `tick-identity-check-<run-id>` (unique per run), 0 free seats, no repos, day
  `1970-01-01`, 0 micros, and a swap with a stale `expected` that conflicts and
  writes nothing. The same four from a pod as `default` in `relais` (a valid
  token with audience `relais-primary`, another ServiceAccount) → 401. Then a task principal: a uniquely named throwaway pod in `relais-primary` as
  its `relais-primary` ServiceAccount (restricted, no automounted token), a token
  with audience `relais-primary` bound to that pod's UID, and a 10-minute
  `task_grant` row inserted by SQL without upserting → 403 for all four.
- The script's contract. It reads each HTTP status from `wget -S -T 10`'s
  stderr, never from wget's exit status, which is 1 for a 401 and for a DNS
  failure alike. It prints the kube context first, then one line per call on
  stdout, `PASS|FAIL <caller> <op> expected <code> got <code>`, where `got none`
  (no status line) never passes; diagnostics go to stderr, and it reads no
  terminal input. It exits 0 when all twelve pass, 1 on a wrong status, 2 on
  usage, 3 when it could not run (kubectl, pod start, connection, timeout).
  The minted task token reaches the pod on stdin (`kubectl exec -i`), never in a
  pod spec, an argument or the output. An EXIT trap, set before anything is
  created and reached on INT and TERM, deletes only what this run created: its
  pods, its inserted `task_grant` row and its sentinel's `fleet_node` and
  `fleet_spend` rows, never a row that was there before, and prints the
  command to run if a delete fails; a query then shows none left.
- Audit rows show the operator holder on the 200s and `task:<scope>` on the
  403s; a 401 is recorded as caller `?`, op `auth`, its reason in the
  primary's log.

## Rollback

Revert the homelab commit (image back to `main-e8817a9`, the ServiceAccount
and the operator line removed). The row stays in the database, so revoke it:
`DELETE FROM operator WHERE subject = 'system:serviceaccount:relais:relais-tick';`
Confirm with a `SELECT` that it is gone.

## Decision log

- 2026-12-26: a ServiceAccount token, not a client certificate, because the tick
  runs in the cluster. TokenReview is already the primary's verifier (an-t12).
  A certificate would need a cert-manager issuer, a hairpin out through the
  gateway to 8081, and a rotated key in the pod. decided-by: agent (ADR-0080).
- 2026-12-26: operator ServiceAccounts are rows of the existing `operator`
  table, seeded from `operators.txt`, rather than a new environment variable,
  so there is one list of operators. A line in `operators.txt` grants; the seed only inserts, so revoking (or rolling back Phase 3) means removing the line and running `DELETE FROM operator WHERE subject = 'system:serviceaccount:relais:relais-tick'`.
  decided-by: agent (ADR-0080).
- 2026-12-26: a pod binding is required, so a token minted by hand without
  `--bound-object-kind Pod` is not an operator. decided-by: agent (ADR-0080).
- 2026-12-26 (implementation): the Verification sentence "The minted task
  token reaches the pod on stdin (`kubectl exec -i`), never in a pod spec, an
  argument or the output" is superseded. Each in-cluster caller of the check,
  the task included, gets its token as a projected volume of its own throwaway
  pod (audience `relais-primary`, 600 s, bound to that pod), so no token is
  minted, held by the Mac or piped through `kubectl`. The token is in `wget`'s
  argv inside that one-container pod, which ends with the run, and never in a
  pod spec or the output. `kubectl exec -i` was also dropped: it hung when run
  without a terminal. decided-by: agent (ADR-0080).
- 2026-12-26 (implementation): the check as built goes beyond the script
  contract above. A fourth caller, the Mac, calls `fleet_control` on the 8081
  door with its client certificate (`--no-mac` skips it). Two more lines read
  back the persisted sentinel beat and spend, so a full run has 15 lines (14
  with `--no-mac`), not twelve. The tick and Mac lines expect a status and a
  result tag (`200 done`). Exit 3 also covers a failed cleanup, and 130 or 143
  a signal. The pods are created with `kubectl apply`.
  decided-by: agent (ADR-0080).

<!-- panel: repos=relais,relais-fabric,homelab adds=contract reviewers=backend,lang:rust,platform,tui,unix,architect,po,codex body-sha=6c3cb5481468 -->

## Observed after the rollout (2026-12-27)

- Primary pod `relais-primary-556b4646b5-42rwx` 2/2 Running, 0 restarts, image `main-800ec77`; the seed Job Completed; `SELECT subject FROM operator` lists the Mac's `CN=…` row and `system:serviceaccount:relais:relais-tick`.
- Audit rows of the live run: the four tick calls carry caller `operator:system:serviceaccount:relais:relais-tick` (`recorded`, `read`, `conflict`); the four task calls `task:tick-identity-check-<run>` with `forbidden`; the four other-ServiceAccount calls caller `?`, op `auth`, `unauthenticated`; the Mac `operator:CN=…` `read`.
- No pod named `tick-identity-check*` remains in any namespace.
