+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A hold on a passing cause comes back to the tick by itself

## Question

An event's model run that answers `HELD` is final. `decide()` in
`crates/relais/src/programme/drive.rs` returns `Skip` for a started run that
`run_seen` reads as `Fine`, and a readable `HELD` answer is `Fine`. The
held-event brief (`brief()`, the `Held | Ended` arm) also says "do not retry
what you could not do". Nothing reads that ticket again.

On 2026-12-14 the drive stores held 223 `HELD` verdicts, and 71 of their
tickets were still open. Most of the causes pass on their own:

- CI still pending after the run's 20 to 50 minute poll (homelab an-t96,
  an-t191, an-t195, t48; schema-studio t58, t62);
- `greensummit/push-gate` never posted (decisions f88, f91, f145; triage-inbox
  t09);
- host load starved the push gate or a hook (decisions f165; blue-factory t88;
  greenrack f32, f35; duro-app t45; homelab t38);
- duplicate ticket ids on `origin/main` (relais f73, f79, f80, f94, f144);
- a release not out yet (happier f08, f10, f11, f13; decisions f224).

Several of these verdicts say "relaunch once load drops", and nothing does it.

The question: how does the run say whether its `HELD` waits on a passing
cause or on the person, and how does the tick come back to a passing one?

The agent's starting judgement, which the plan may change with evidence:

- The run's last line says it: `HELD wait: <reason>` for a passing cause,
  `HELD person: <reason>` for a secret, `sudo`, a physical step, or a decision
  on a `hitl` ticket. A bare `HELD` reads as `person`, so older answers keep
  their meaning.
- A `wait` hold is re-run after a growing backoff, for example 1 h, 2 h, 4 h,
  8 h, then daily. A `wait` hold still open after 5 re-runs pages as
  `ticket_held` and stops, like a `person` hold. The re-runs count toward the
  per-programme caps and the spend ceiling.
- The brief stops saying "do not retry what you could not do" for a `wait`
  cause. It tells the run to classify the hold, and when it re-checks a
  `DONE` fold whose PR has since merged, to finish the fold.

## Look at

- `crates/relais/src/programme/drive.rs`: `decide`, `Decision`, `Entry`
  (`attempts`, `earlier`, `network_retries`), `brief`.
- `crates/relais/src/cli/programme/drive.rs`: `run_seen`, and the
  `NETWORK_BACKOFF_SECS` path that already re-runs an event after a backoff
  (t43).
- [t36](t36-rearm-given-up-events.md) and
  [t37](t37-rearmed-events-reach-done.md): `rearm`, the hand version of this.
- `~/.local/state/relais/drive/*/events.json` and `runs/<session>.json`: the
  real verdicts. The recipe below counts them.

Recipe (the agent runs it on request): for each `drive/*/events.json` entry,
read the last line of `runs/<session>.json`'s `result`; count `HELD` lines
by kind and cause, and check whether each ticket still reads open on its
origin.

## Answer looks like

A merged change with tests:

- a `wait` hold is re-run after its backoff, and a `person` hold is not;
- a `DONE` fold whose PR was pending is re-run, and closes the ticket once the
  PR has merged;
- a `wait` hold past its re-run limit pages once and stops.

The Resolution gives the classification rule, the backoff, the limit, and the
count of the store's held verdicts that each class would get.

## Resolution

gist: an event run ending `HELD wait: <reason>` is run again after 1 h, 2 h, 4 h, 8 h, then daily, and pages as `ticket_held` after 5 re-runs; any other `HELD` stays final.

- Classification rule: the last non-blank line of the event run's answer. `HELD wait: ...` is `wait`; `HELD person: ...`, a bare `HELD` and any other `HELD` text are `person`, so older answers keep their meaning; no `HELD` line is neither.
- Backoff: measured from the start of the last run, 1 h, 2 h, 4 h, 8 h, then 24 h. Limit: `WAIT_RERUNS_MAX = 5` re-runs; a `wait` hold still held after them pages once and stops. While re-runs are left, `ticket_held` is not appended.
- A re-run pushes the old run into `earlier`, so it counts toward the per-day caps and the spend ceiling; it resets `attempts`. The `DONE` fold brief now asks for `HELD wait:` when the PR is only pending, and the re-run finishes the fold once it has merged. The held brief no longer says "do not retry" for a passing cause.
- Counts over the 138 `HELD` answers in `~/.local/state/relais/drive/*/` on 2026-12-15: 0 `wait`, 138 `person`. None of them says `wait`, as the format is new; they keep their meaning. Only new answers are re-run.
- Code: `programme/drive.rs` (`hold_class`, `wait_backoff_secs`, `wait_due`, `Decision::Rerun`, `Entry.waits`, `brief`), `cli/programme/drive.rs` (`decide`, `next_attempt`, `settle`); tests beside them.
