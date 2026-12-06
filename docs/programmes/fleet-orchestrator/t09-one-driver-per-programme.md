+++
type = "research"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# One driver per programme is enforced

## Question

ADR-0092: ticket claims keep two drivers off one ticket, not off one
programme, and nothing enforces the latter. An orchestrator that starts
drives would make two drivers of one programme likely (it starts one while
a person resumes one). What mechanism refuses a second live driver: a
driver claim in the claim store, the `driver` row `watch` already reports,
or a lock under the programme's lock? What does a refused driver do?

## Look at

- `crates/relais/src/programme/claim/` (claim kinds, the per-programme lock)
  and `watch*` (how a `driver` row is found).
- The programme skill's Drive loop, step 0.

## Answer looks like

The mechanism, how a dead driver's hold is freed (by the watcher), the
refused driver's one-line exit, and a task ticket for the change.

## Resolution

Relais inspect run `run-661f0ccf1c909-10716`, 2026-12-06: read the claim
store, `watch`, `launch`, the CLI and the skill's drive loop; nothing was run.

gist: a per-programme driver lease, `<claims>/<repo>/<slug>/driver.lease`, taken by a new `relais programme drive` at drive step 0 under the programme lock and freed by the watcher like a dead claim; a second live driver exits 3.

- **Rejected:** holding the programme lock for a drive (every claim would
  time out after its 2 s wait); the `driver` row (inferred, not stored: a
  driver that has launched nothing has none); a new claim `Kind` (an older
  binary holds an unknown kind for only 60 s).
- **Lease:** not a `*.toml`, so `read_all`, `sweep` and the frontier skip
  it. It holds `session`, `claimed_at`, `refreshed_at`. Acquire is free when
  there is no lease or the holder is `dead` or `ended` (`watch::judge`);
  `alive`, `silent` or `unknown` refuse. Refreshed at each refill; 8 h expiry
  as a fallback. Step 0 order: source, status, `drive`, then `launches`.
- **Freeing:** the watcher lists the holder as a `driver` row; `--resume`
  keeps the session id, so the resumed driver keeps the lease; otherwise
  `end_session` frees it, which needs `has_work_claim_in`,
  `has_work_claim`, `remove_work` and `watch`'s `skip_reason` to count the
  lease.
- **Refused driver:** exit 3, `relais: <repo> <slug> is driven by <session8>
  (<state>, refreshed <n> min ago); this session does not drive it`, then
  `next: relais programme watch <slug> --dir <dir> --end-dead`. The skill
  stops with `cannot drive <map dir>: driven by <session8> (<state>)` and no
  clear line. `--steal` only on the person's word.
- **Limit:** the lease is host-local; drivers on two hosts (cluster) are not
  covered: see fog.

Ticket: t17 (dropped 2026-12-06).

Superseded 2026-12-06 (re-chart): the tick is the only driver, under the
programme lock it already takes, and the skill's drive runs the same tick
code for one map, so no lease is built (t17 dropped). See
[t27](t27-tick-drives-programmes.md).
