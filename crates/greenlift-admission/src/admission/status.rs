//! What the state machine reports about itself: the status snapshot,
//! the enforcement line, and read-only queries on one dispatch.

use std::collections::BTreeMap;
use std::time::Instant;

use greenlift_policy::policy::ConcurrencyLimits;
use serde::{Deserialize, Serialize};

use super::{AdmissionState, Attribution, Binding, CapGroup, Dispatch, DispatchSource, Parentage};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RunStatus {
    pub session_id: String,
    pub budget_micros: Option<i64>,
    /// Outstanding, unsettled reservations.
    pub reserved_micros: i64,
    /// Settled actual spend, with unknown usage carried at its
    /// reservation as a lower bound.
    pub settled_micros: i64,
    /// Dispatches whose usage settled as unknown: the totals above are a
    /// lower bound, not a figure (SPEC §23).
    pub uncertain_settlements: u32,
    pub admitted_total: u32,
    pub active: u32,
    pub waiting: u32,
    pub queued: u32,
    pub cancelled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct StatusSnapshot {
    pub limits: ConcurrencyLimits,
    pub active_by_class: BTreeMap<String, u32>,
    pub waiting: u32,
    pub queued: u32,
    /// Dispatches whose lease is past grace without a checkable process.
    pub stale_leases: u32,
    pub sessions: Vec<String>,
    pub runs: BTreeMap<String, RunStatus>,
    /// Active seats beyond a cap, from parents that resumed after
    /// waiting: bounded by the number of waiters, by `max_over_admitted`,
    /// and visible.
    pub over_admitted: u32,
    /// Every dispatch with a process bound to it, and how old the
    /// liveness check behind that binding is (A13). Nothing portable
    /// proves a PID still names the process it named at bind time (see
    /// `procs::alive`), so the age of the evidence is what can honestly
    /// be shown — and a signal is only ever sent to a PID that is still
    /// alive now.
    #[serde(default)]
    pub bound_processes: BTreeMap<String, BoundProcess>,
    /// Every dispatch bound to a hook-admitted agent with no process id:
    /// the other kind of binding, held on a lease rather than a checked
    /// pid, and never conflated with `bound_processes` (SPEC §23).
    #[serde(default)]
    pub leased_agents: BTreeMap<String, LeasedAgentBinding>,
    /// Exclusive write leases by worktree path, each naming its holder
    /// (SPEC §23). Root verification waits for the relevant ones to be
    /// gone.
    #[serde(default)]
    pub write_leases: BTreeMap<String, String>,
    /// Live (not yet released) dispatches, by [`DispatchSource::as_str`] —
    /// the count `relais coordinator status`'s enforcement line names for
    /// hook-admitted spawns, since a released dispatch is no longer
    /// holding a seat to be capped at all.
    #[serde(default)]
    pub active_by_source: BTreeMap<String, u32>,
    /// Every dispatch this coordinator has admitted by
    /// [`DispatchSource::as_str`] since this process started, NOT
    /// counting what it re-adopted from the process it replaced: an
    /// adopted dispatch was let through by a coordinator that is gone,
    /// and counting it here would give the managed path a lifetime
    /// reaching back through elections while the hook path — which
    /// writes no ledger row and so is never adopted — restarted at
    /// zero, under one label. Kept
    /// alongside `active_by_source` rather than instead of it, because
    /// "how many were ever let through" and "how many are live right now"
    /// are different questions the enforcement line answers both of.
    #[serde(default)]
    pub admitted_by_source: BTreeMap<String, u32>,
    /// Hook-admitted leases held past `agent_lease_ttl` with no heartbeat
    /// renewing them — not yet reaped by reconcile, but already expired.
    /// Reported apart from `stale_leases`, which also counts a pid
    /// binding past `LEASE_GRACE`: the enforcement line's "seat held from
    /// bind until `SubagentStop` or its lease" claim is about this count
    /// specifically.
    #[serde(default)]
    pub expired_hook_leases: u32,
    /// Live dispatches adopted from a ledger row written before the
    /// migration that added `source`, `parent_dispatch` and `depth`
    /// (SPEC §23): the caps still bind on these, but on a session and a
    /// reservation only — their parent and depth were never recorded and
    /// are enforced as root/zero rather than known. Counted apart so a
    /// person can see how much of what is live rests on a complete
    /// record and how much does not.
    #[serde(default)]
    pub adopted_pre_migration: u32,
}

/// A process bound to a dispatch, and how stale the check that bound it
/// is (C6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundProcess {
    pub pid: u32,
    /// Seconds since this PID was checked alive and recorded. The window
    /// in which the OS could have recycled the number starts there.
    pub bound_for_secs: u64,
}

/// How a fact this crate did not observe directly was arrived at.
///
/// Nothing in a single hook payload joins the tool call that admitted an
/// agent to the agent that then ran (SPEC §23): the spawn carries no
/// `agent_id` and the start carries no `tool_use_id`. A binding built
/// from that join has to say whether the join was unambiguous or chosen
/// among candidates, so a later reader of a seat, a cost or a parentage
/// can tell evidence from a guess rather than trusting a comment to have
/// kept up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "provenance", rename_all = "snake_case")]
pub enum Provenance {
    /// Established without ambiguity: exactly one candidate to join to.
    Known,
    /// Chosen among more than one candidate, on the basis named.
    Inferred { basis: String },
    /// Not established at all.
    Unknown,
}

/// A hook-admitted agent bound to a dispatch with no process id behind
/// it: the hook path never reports one, so there is nothing to check
/// against the process table (C6 does not apply here — there is no
/// process). The binding stands on a lease instead, which lapses at
/// `agent_lease_ttl` rather than being checked, and `provenance` records how
/// sure the join that produced `agent_id` is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeasedAgentBinding {
    pub agent_id: String,
    pub provenance: Provenance,
    /// Seconds since this lease was taken or last renewed by a
    /// heartbeat. Past the coordinator's `agent_lease_ttl` — NOT
    /// `LEASE_GRACE`, which governs a pid binding — it is reported as
    /// expired.
    pub leased_for_secs: u64,
}

/// What a gate can actually enforce, for reports (SPEC §23: observed-only
/// paths are labelled, never claimed as guarantees). The three read as
/// what a person would ask: in-process caps bind inside one process,
/// coordinator caps bind across every tab of this OS user, observed means
/// relais is watching and refusing nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Enforcement {
    /// One process holds the state: caps bind within this process, and
    /// say nothing about a second tab.
    InProcess,
    /// The shared per-user coordinator: caps bind across every tab of
    /// this OS user.
    Coordinator,
    /// Nothing is capping this session at all — no hook wired, or the
    /// coordinator unreachable with `on_coordinator_unreachable =
    /// "carry_on"` in force. The honest answer, not a guess dressed up as
    /// one of the other two.
    #[default]
    Observed,
}

impl Enforcement {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InProcess => "managed (in-process)",
            Self::Coordinator => "managed (coordinator)",
            Self::Observed => "observed only (nothing is capped)",
        }
    }
}

impl std::fmt::Display for Enforcement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The sentence `relais coordinator status` and `relais report` both
/// print, derived from the coordinator's own counts rather than asserted
/// beside them (SPEC §23) — the reason `main.rs` no longer carries this as
/// a string literal nothing computes.
///
/// Names what IS capped for a hook-admitted spawn — agent count per
/// session and per run, the seat held from `PostToolUse` bind until
/// `SubagentStop` or its lease — and what is NOT, just as plainly: depth,
/// because nothing in a single hook payload joins a spawn to the dispatch
/// it descends from, and spend, because the run a hook registers carries
/// no budget and the coordinator only ever refuses on budget for a run
/// that has one.
pub fn enforcement_line(enforcement: Enforcement, snapshot: &StatusSnapshot) -> String {
    let source = DispatchSource::HookAdmitted.as_str();
    let live = snapshot.active_by_source.get(source).copied().unwrap_or(0);
    let admitted = snapshot
        .admitted_by_source
        .get(source)
        .copied()
        .unwrap_or(0);
    // Branching on the enforcement is the whole point: the counts below
    // describe a cap that is in force, and printing them under
    // `Observed` would say "nothing is capped" and then describe the
    // capping in the same breath. A sentence that contradicts itself is
    // worse than the literal this replaced, because it looks computed.
    match enforcement {
        // The variant's own label already says nothing is capped, so
        // this half says only WHY and what that leaves true.
        Enforcement::Observed => format!(
            "enforcement: {enforcement} — either no relais hook is wired into this session's \
             settings.json (`relais install --claude --hooks`), or the coordinator could not \
             be reached and `on_coordinator_unreachable` is `carry_on`. Spawns are seen and \
             recorded, and none of them can be refused ({live} hook-admitted seat(s) still \
             held from before)"
        ),
        Enforcement::InProcess | Enforcement::Coordinator => format!(
            "enforcement: {enforcement} — hook-admitted spawns are capped on agent count per \
             session and per run, the seat held from PostToolUse bind until SubagentStop or \
             its lease ({live} live, {admitted} admitted total, {} expired lease(s) not yet \
             reaped); depth IS enforced through the existing depth check when a spawn's own \
             PreToolUse names a caller (`agent_id`) this coordinator holds a binding for — a \
             top-level spawn names no caller and enforces no depth beyond its self-report, and \
             a caller with no binding (never bound, or its lease lapsed) resolves to no parent \
             and is admitted rather than refused for it; spend is still NOT enforced on this \
             path (the run it registers carries no budget)",
            snapshot.expired_hook_leases,
        ),
    }
}

impl AdmissionState {
    pub fn status(&self, now: Instant) -> StatusSnapshot {
        let mut active_by_class: BTreeMap<String, u32> = BTreeMap::new();
        let mut bound_processes: BTreeMap<String, BoundProcess> = BTreeMap::new();
        let mut leased_agents: BTreeMap<String, LeasedAgentBinding> = BTreeMap::new();
        let mut waiting = 0;
        let mut stale_leases = 0;
        let mut active_by_source: BTreeMap<String, u32> = BTreeMap::new();
        let mut expired_hook_leases = 0;
        let mut adopted_pre_migration = 0;
        for (id, dispatch) in &self.dispatches {
            // A lease is the hook's way of holding a seat without a pid,
            // but `bind_agent_lease` is callable for any dispatch, so a
            // MANAGED one that took a lease would otherwise be counted
            // here and reported under a sentence that is entirely about
            // the hook path. The source is what the count claims to be
            // about, so the source is what it filters on.
            if dispatch.source == DispatchSource::HookAdmitted
                && matches!(dispatch.binding, Binding::Leased { .. })
                && Self::lease_is_stale(
                    &dispatch.binding,
                    now.saturating_duration_since(dispatch.last_heartbeat),
                    self.agent_lease_ttl,
                )
            {
                expired_hook_leases += 1;
            }
            match &dispatch.binding {
                Binding::Bound { pid, at } => {
                    bound_processes.insert(
                        id.clone(),
                        BoundProcess {
                            pid: *pid,
                            bound_for_secs: now.saturating_duration_since(*at).as_secs(),
                        },
                    );
                }
                Binding::Leased {
                    agent_id,
                    provenance,
                    since,
                } => {
                    leased_agents.insert(
                        id.clone(),
                        LeasedAgentBinding {
                            agent_id: agent_id.clone(),
                            provenance: provenance.clone(),
                            leased_for_secs: now.saturating_duration_since(*since).as_secs(),
                        },
                    );
                }
                Binding::Unbound { .. } => {}
            }
            if dispatch.lifecycle.released() {
                continue;
            }
            if dispatch.lifecycle.waiting() {
                waiting += 1;
                continue;
            }
            *active_by_class
                .entry(dispatch.class.as_str().to_string())
                .or_default() += 1;
            *active_by_source
                .entry(dispatch.source.as_str().to_string())
                .or_default() += 1;
            if dispatch.attribution == Attribution::PreMigration {
                adopted_pre_migration += 1;
            }
            // The SAME rule `reconcile` applies, called rather than
            // restated: a leased binding lapses on `agent_lease_ttl` and
            // everything else on `LEASE_GRACE`. Reading `LEASE_GRACE`
            // for both here reported a lease aged between the two as
            // healthy while reconcile was already expiring it — one
            // fact, two derivations, disagreeing on every lease in that
            // window.
            if Self::lease_is_stale(
                &dispatch.binding,
                now.saturating_duration_since(dispatch.last_heartbeat),
                self.agent_lease_ttl,
            ) && dispatch.binding.pid().is_none()
            {
                stale_leases += 1;
            }
        }
        // Per cap GROUP, not per class: two classes sharing one cap
        // overshoot it together, and counting them apart hid half of it
        // (A3).
        let over_admitted = CapGroup::ALL
            .into_iter()
            .map(|group| {
                let active = self.active_count(group, None);
                self.group_cap(group)
                    .map_or(0, |cap| active.saturating_sub(cap))
            })
            .sum();
        let runs = self
            .runs
            .iter()
            .map(|(run_id, run)| {
                let dispatches: Vec<&Dispatch> = self
                    .dispatches
                    .values()
                    .filter(|dispatch| &dispatch.run_id == run_id)
                    .collect();
                (
                    run_id.clone(),
                    RunStatus {
                        session_id: run.session_id.clone(),
                        budget_micros: run.budget,
                        reserved_micros: dispatches.iter().map(|d| d.reserved).sum(),
                        settled_micros: run.settled,
                        uncertain_settlements: run.uncertain,
                        admitted_total: run.admitted_total,
                        active: dispatches
                            .iter()
                            .filter(|d| d.lifecycle.holds_seat())
                            .count() as u32,
                        waiting: dispatches.iter().filter(|d| d.lifecycle.waiting()).count() as u32,
                        queued: self
                            .queue
                            .iter()
                            .filter(|queued| &queued.request.run_id == run_id)
                            .count() as u32,
                        cancelled: run.cancelled,
                    },
                )
            })
            .collect();
        StatusSnapshot {
            limits: self.limits.clone(),
            active_by_class,
            waiting,
            queued: self.queue.len() as u32,
            stale_leases,
            sessions: self.sessions.keys().cloned().collect(),
            runs,
            over_admitted,
            bound_processes,
            leased_agents,
            write_leases: self
                .write_leases
                .iter()
                .map(|(worktree, lease)| (worktree.clone(), lease.holder.clone()))
                .collect(),
            active_by_source,
            admitted_by_source: self
                .admitted_by_source
                .iter()
                .map(|(source, count)| (source.as_str().to_string(), *count))
                .collect(),
            expired_hook_leases,
            adopted_pre_migration,
        }
    }

    /// Parent evidence for a dispatch. `None` is a dispatch this
    /// coordinator does not hold; the three states of a dispatch it does
    /// are [`Parentage`]'s variants.
    pub fn parentage(&self, dispatch_id: &str) -> Option<Parentage> {
        self.dispatches.get(dispatch_id).map(|dispatch| {
            match (dispatch.parent.clone(), dispatch.parent_known) {
                (None, _) => Parentage::Root,
                (Some(parent), true) => Parentage::Known { parent },
                (Some(parent), false) => Parentage::Unrecognised { parent },
            }
        })
    }

    pub fn depth_of(&self, dispatch_id: &str) -> Option<u32> {
        self.dispatches
            .get(dispatch_id)
            .map(|dispatch| dispatch.depth)
    }

    /// The raw `caller_agent_id` a dispatch was admitted with, whether or
    /// not it resolved to `parent` — `Some(None)` for a dispatch this
    /// coordinator holds that named no caller at all, `Some(Some(agent))`
    /// for one that did (resolved or not), `None` for a dispatch this
    /// coordinator does not hold. Distinguishing an unresolved caller from
    /// no caller at all is the whole reason this is kept apart from
    /// [`Self::parentage`], which reports `Root` for both.
    pub fn caller_agent_id_of(&self, dispatch_id: &str) -> Option<Option<&str>> {
        self.dispatches
            .get(dispatch_id)
            .map(|dispatch| dispatch.caller_agent_id.as_deref())
    }

    /// True when nothing is registered as active, waiting or queued AND
    /// every registered run has reached an end state — the coordinator's
    /// idle-exit condition.
    ///
    /// The run clause is load-bearing. A run spends minutes between
    /// dispatches — snapshotting, verifying the candidate — with no
    /// dispatch and nothing queued. Judging idleness on dispatches alone
    /// made the daemon unlink its socket and lock mid-run, and the run's
    /// next `admit` came back `blocked:admission_unavailable` or
    /// `UnknownRun` because `RemoteGate` never re-elects: idle-exit
    /// killed the very run it was counting as absent.
    pub fn is_idle(&self) -> bool {
        self.dispatches.is_empty()
            && self.queue.is_empty()
            && self.runs.values().all(|run| run.terminal)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::super::*;
    use super::*;

    /// SPEC §23: `relais coordinator status`'s enforcement line has to
    /// name both halves — what a hook-admitted spawn IS capped on (agent
    /// count, and now depth through a resolved caller) and what it is
    /// still NOT (spend, and depth beyond a resolved caller) — derived
    /// from the coordinator's own counts rather than a string nothing
    /// computes.
    #[test]
    fn the_enforcement_line_names_what_hook_admitted_spawns_are_and_are_not_capped_on() {
        let mut state = state();
        let t0 = Instant::now();
        let request = DispatchRequest {
            disk: None,
            source: DispatchSource::HookAdmitted,
            ..req("hook-agent", "run-a", "tab-a")
        };
        assert!(granted(state.request(&request, t0)));
        assert_eq!(
            state.bind_agent_lease("hook-agent", "agent-01", Provenance::Known, t0),
            BindOutcome::Bound
        );
        let snapshot = state.status(t0);
        let line = enforcement_line(Enforcement::Coordinator, &snapshot);
        assert!(line.contains("1 live"), "{line}");
        assert!(line.contains("1 admitted total"), "{line}");
        assert!(
            line.contains("agent count per session and per run"),
            "names what hook-admitted spawns ARE capped on: {line}"
        );
        let lower = line.to_lowercase();
        assert!(
            lower.contains("depth") && lower.contains("is enforced"),
            "must no longer claim depth is universally unenforced on the hook path: {line}"
        );
        assert!(
            lower.contains("spend") && lower.contains("not enforced"),
            "spend is still not enforced on this path: {line}"
        );
    }

    /// The line still has to stay honest about what a resolved caller does
    /// NOT cover: a top-level spawn (this one) names no caller at all, so
    /// it enforces no depth beyond its own self-report — the sentence
    /// names that gap by name rather than letting "depth is enforced"
    /// alone imply every hook-admitted spawn now carries one.
    #[test]
    fn the_enforcement_line_still_names_the_cases_a_resolved_caller_does_not_cover() {
        let mut state = state();
        let t0 = Instant::now();
        let request = DispatchRequest {
            disk: None,
            source: DispatchSource::HookAdmitted,
            ..req("hook-top-level", "run-a", "tab-a")
        };
        assert!(granted(state.request(&request, t0)));
        let snapshot = state.status(t0);
        let line = enforcement_line(Enforcement::Coordinator, &snapshot);
        let lower = line.to_lowercase();
        assert!(
            lower.contains("no caller") || lower.contains("top-level"),
            "names the top-level case a resolved caller does not cover: {line}"
        );
        assert!(
            lower.contains("no binding") || lower.contains("lapsed"),
            "names the unresolvable-caller case too: {line}"
        );
        // Resolving a caller buys DEPTH and nothing else. The run a hook
        // registers still carries no budget, so a line that stopped
        // saying so would be claiming an enforcement this change did not
        // add — the failure mode this whole sentence exists against.
        assert!(
            lower.contains("spend is still not enforced"),
            "must keep saying spend is unenforced on the hook path: {line}"
        );
    }

    /// The other half of that sentence, and the one that shipped
    /// self-contradictory: under `Observed` nothing is capping anything,
    /// so the line must not go on to describe the capping. A report with
    /// no coordinator reachable renders exactly this, which is the
    /// default path, not an edge.
    #[test]
    fn the_enforcement_line_under_observed_does_not_describe_caps_it_just_denied() {
        let line = enforcement_line(Enforcement::Observed, &StatusSnapshot::default());
        let lower = line.to_lowercase();
        assert!(
            lower.contains("nothing is capped"),
            "the label says so plainly: {line}"
        );
        assert!(
            !lower.contains("are capped on agent count"),
            "and must not then describe the caps in the same breath: {line}"
        );
        assert!(
            lower.contains("hooks") || lower.contains("hook"),
            "it points at the two reasons nothing is capping: {line}"
        );
    }

    /// An expired LEASE is reported as a hook-path number, so a managed
    /// dispatch that took one must not be counted under a sentence that
    /// is entirely about hook-admitted spawns.
    #[test]
    fn an_expired_lease_on_a_managed_dispatch_is_not_counted_as_a_hook_lease() {
        let mut state = state();
        let t0 = Instant::now();
        let managed = req("managed-one", "run-a", "tab-a");
        assert!(granted(state.request(&managed, t0)));
        assert_eq!(
            state.bind_agent_lease("managed-one", "agent-01", Provenance::Known, t0),
            BindOutcome::Bound
        );
        let expired = t0 + state.agent_lease_ttl + Duration::from_secs(1);
        assert_eq!(
            state.status(expired).expired_hook_leases,
            0,
            "the lease expired, but the dispatch is managed, not hook-admitted"
        );

        let hooked = DispatchRequest {
            disk: None,
            source: DispatchSource::HookAdmitted,
            ..req("hook-one", "run-a", "tab-a")
        };
        assert!(granted(state.request(&hooked, t0)));
        assert_eq!(
            state.bind_agent_lease("hook-one", "agent-02", Provenance::Known, t0),
            BindOutcome::Bound
        );
        assert_eq!(
            state.status(expired).expired_hook_leases,
            1,
            "and the hook-admitted one is"
        );
    }

    // C1: the daemon used to unlink its socket under a run that was
    // merely between dispatches.
    #[test]
    fn a_run_between_dispatches_is_not_idle() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("d1", "run-a", "tab-a"), t0)));
        state.release("d1", t0);
        state.settle("d1", Some(1), t0);
        assert!(
            state.dispatches.is_empty(),
            "the dispatch is settled and gone"
        );
        assert!(
            !state.is_idle(),
            "run-a is registered and unfinished: it is verifying, not absent"
        );
        // The root runner reports the run over; now the daemon may exit.
        assert!(state.finish_run("run-a").applied());
        assert!(state.finish_run("run-b").applied());
        assert!(state.finish_run("run-c").applied());
        assert_eq!(state.finish_run("run-unknown"), LifecycleOutcome::Unknown);
        assert!(state.is_idle());
        // Reconcile reaps the terminal rows; a cancelled run is terminal.
        state.reconcile(t0, &|_pid| true);
        assert!(state.status(t0).runs.is_empty());
        // A run that never reports finished still stops holding the
        // daemon open once its root runner has been silent long enough.
        state.register_run(
            &RunRegistration {
                run_id: "run-z".into(),
                session_id: "tab-z".into(),
                budget_micros: None,
                max_agents: None,
                max_depth: None,
            },
            t0,
        );
        assert!(!state.is_idle());
        state.reconcile(t0 + RUN_ABANDON_GRACE + Duration::from_secs(60), &|_pid| {
            true
        });
        assert!(state.is_idle(), "an abandoned run cannot pin the daemon");
    }

    // A13: the moment a PID was checked alive is evidence with an age,
    // and both the snapshot and every signal handed over carry it.
    #[test]
    fn a_bound_process_is_visible_with_the_age_of_its_liveness_check() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("d1", "run-a", "tab-a"), t0)));
        assert!(state.status(t0).bound_processes.is_empty());
        bind_live(&mut state, "d1", 4242, t0);
        let later = t0 + Duration::from_secs(30);
        assert_eq!(
            state.status(later).bound_processes["d1"],
            BoundProcess {
                pid: 4242,
                bound_for_secs: 30
            }
        );
        let signals = state.cancel_dispatch("d1", later);
        assert_eq!(signals[0].bound_at, t0, "the signal names its evidence");
    }
}
