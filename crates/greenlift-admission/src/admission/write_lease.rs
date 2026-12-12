//! One writer per worktree (SPEC §23): the exclusive write lease a
//! writing dispatch holds and verification waits on.

use std::time::Instant;

use std::collections::BTreeMap;

use super::{AdmissionState, ReleaseWriteOutcome, WriteLeaseOutcome};

/// One worktree's exclusive write lease (SPEC §23: "concurrent writers
/// need separate worktrees or explicitly non-overlapping write leases;
/// scope checks alone are not filesystem isolation").
#[derive(Debug, Clone, PartialEq, Eq)]
struct WriteLease {
    holder: String,
    since: Instant,
}

/// The write leases by worktree path. Only this file reads or writes the
/// map; other jobs drop a finished dispatch's leases or list the holders.
#[derive(Debug, Default)]
pub(super) struct WriteLeases(BTreeMap<String, WriteLease>);

impl WriteLeases {
    /// A worker that is over does not still hold a worktree.
    pub(super) fn release_held_by(&mut self, dispatch_id: &str) {
        self.0.retain(|_, lease| lease.holder != dispatch_id);
    }

    /// Worktree path and holder of every lease, in path order.
    pub(super) fn holders(&self) -> BTreeMap<String, String> {
        self.0
            .iter()
            .map(|(worktree, lease)| (worktree.clone(), lease.holder.clone()))
            .collect()
    }
}

impl AdmissionState {
    /// Take the exclusive write lease on a worktree for a dispatch
    /// (SPEC §23: "concurrent writers need separate worktrees or
    /// explicitly non-overlapping write leases"). Idempotent for the
    /// holder; false when somebody else holds it.
    ///
    /// The runner takes it for every candidate-writing dispatch after
    /// admission and before the process exists, releases it when the
    /// process has ended, and verification waits for the worktree's
    /// holder to be gone before snapshotting (`RunEngine::wait_for_writers`).
    /// Each writing attempt still gets its own worktree — the lease is
    /// the coordinator-side record that lets a second writer be refused
    /// and a straggler be waited for, across tabs.
    pub fn acquire_write(
        &mut self,
        worktree: &str,
        dispatch_id: &str,
        now: Instant,
    ) -> WriteLeaseOutcome {
        match self.write_leases.0.get(worktree) {
            Some(lease) if lease.holder == dispatch_id => WriteLeaseOutcome::Taken,
            Some(lease) => WriteLeaseOutcome::HeldBy {
                holder: lease.holder.clone(),
            },
            None => {
                self.write_leases.0.insert(
                    worktree.to_string(),
                    WriteLease {
                        holder: dispatch_id.to_string(),
                        since: now,
                    },
                );
                WriteLeaseOutcome::Taken
            }
        }
    }

    /// Release a write lease. Only its holder can: another dispatch
    /// asking is a bug or a race, and silently freeing somebody else's
    /// lease is how two writers end up in one worktree.
    pub fn release_write(&mut self, worktree: &str, dispatch_id: &str) -> ReleaseWriteOutcome {
        match self.write_leases.0.get(worktree) {
            Some(lease) if lease.holder == dispatch_id => {
                self.write_leases.0.remove(worktree);
                ReleaseWriteOutcome::Released
            }
            Some(_) | None => ReleaseWriteOutcome::NotTheHolder,
        }
    }

    /// How many dispatches are writing this worktree: what root
    /// verification waits to reach zero (SPEC §23).
    pub fn writers_active(&self, worktree: &str) -> u32 {
        u32::from(self.write_leases.0.contains_key(worktree))
    }

    /// Who holds a worktree's write lease, and since when.
    pub fn write_lease_holder(&self, worktree: &str) -> Option<(&str, Instant)> {
        self.write_leases
            .0
            .get(worktree)
            .map(|lease| (lease.holder.as_str(), lease.since))
    }
}

#[cfg(test)]
mod tests {
    use crate::admission::tests::*;
    use crate::admission::*;

    // C9 / SPEC §23: "concurrent writers need separate worktrees or
    // explicitly non-overlapping write leases", and root verification
    // waits for the relevant leases to be released. The runner does not
    // take these yet — it gives every writing attempt its own worktree —
    // so this is the coordinator-side half, tested on its own.
    #[test]
    fn a_worktree_has_one_writer_and_verification_can_see_it() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("w1", "run-a", "tab-a"), t0)));
        assert!(granted(state.request(&req("w2", "run-b", "tab-b"), t0)));

        assert_eq!(state.writers_active("/wt/alpha"), 0);
        assert!(state.acquire_write("/wt/alpha", "w1", t0).taken());
        assert!(
            state.acquire_write("/wt/alpha", "w1", t0).taken(),
            "the holder asking again is not a second writer"
        );
        assert_eq!(
            state.acquire_write("/wt/alpha", "w2", t0),
            WriteLeaseOutcome::HeldBy {
                holder: "w1".into()
            },
            "two writers in one worktree is the thing this prevents"
        );
        assert_eq!(state.writers_active("/wt/alpha"), 1);
        assert_eq!(
            state.write_lease_holder("/wt/alpha").map(|held| held.0),
            Some("w1")
        );
        assert_eq!(
            state.write_lease_holder("/wt/alpha").map(|held| held.1),
            Some(t0),
            "and since when"
        );
        // A different worktree is a different lease: writers in their own
        // worktrees do not contend at all.
        assert!(state.acquire_write("/wt/beta", "w2", t0).taken());
        assert_eq!(state.status(t0).write_leases.len(), 2);

        assert_eq!(
            state.release_write("/wt/alpha", "w2"),
            ReleaseWriteOutcome::NotTheHolder,
            "releasing somebody else's lease is how two writers happen"
        );
        assert_eq!(
            state.release_write("/wt/alpha", "w1"),
            ReleaseWriteOutcome::Released
        );
        assert_eq!(state.writers_active("/wt/alpha"), 0);
        assert_eq!(
            state.release_write("/wt/alpha", "w1"),
            ReleaseWriteOutcome::NotTheHolder
        );

        // A writer that ends without releasing does not hold a worktree
        // for ever: settlement drops its leases.
        assert!(state.acquire_write("/wt/gamma", "w2", t0).taken());
        state.release("w2", t0);
        state.settle("w2", Some(0), t0);
        assert_eq!(state.writers_active("/wt/gamma"), 0);
        assert_eq!(state.writers_active("/wt/beta"), 0);
        assert!(state.status(t0).write_leases.is_empty());
    }
}
