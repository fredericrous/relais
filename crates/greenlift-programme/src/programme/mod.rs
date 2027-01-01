// holds-until: 2027-03-31 — directory package kept whole until relais-modularise splits it
//! Programme maps (SPEC §31): `docs/programmes/<slug>/map.md` plus one
//! TOML-frontmatter ticket file per decision, read and queried, never
//! written; [`claim`] is the one store, kept in the state directory and
//! never in a map. Parsing and analysis are pure; only [`load`] touches the
//! filesystem and git, and nothing here opens the ledger.

pub mod analysis;
pub mod budget;
pub mod bumps;
pub mod capacity;
pub mod claim;
pub mod disk_floor;
pub mod drive;
pub(crate) mod fetch_locks;
pub mod frontier;
pub mod gitgate;
pub mod heartbeat;
pub mod herdr;
pub mod hold_review;
mod host;
pub mod ids;
pub mod launch;
pub mod leftovers;
pub mod load;
pub mod main_ci;
pub mod map_merge;
pub mod merge_driver;
pub mod model;
pub mod notify;
pub mod orchestrator;
pub mod outage;
pub mod owner_record;
pub mod par;
pub mod parse;
pub mod pause;
pub mod place;
pub mod plan_holder;
pub mod reap;
pub mod reclaim;
pub mod rename;
pub mod repos;
pub(crate) mod say;
pub(crate) mod sections;
pub mod session_state;
pub mod start_order;
pub mod stranded;
pub mod sweep_spawn;
pub mod waits;
pub mod wants;
pub mod watch;
pub mod words;
pub mod worktree_budget;

/// The name every scoped worker of a programme read carries. The
/// session-start hook reads programmes on its gather thread, and its panic
/// hook keeps a panic on a thread of this name off stderr: the worker's
/// panic is caught at its join, as the gather thread's own is.
pub const WORKER_THREAD_NAME: &str = "greenlift-programme-worker";

/// Spawn `work` on a scoped thread named [`WORKER_THREAD_NAME`]. Like
/// `Scope::spawn`, it panics when the thread cannot start.
pub fn spawn_worker<'scope, 'env, T, F>(
    scope: &'scope std::thread::Scope<'scope, 'env>,
    work: F,
) -> std::thread::ScopedJoinHandle<'scope, T>
where
    F: FnOnce() -> T + Send + 'scope,
    T: Send + 'scope,
{
    std::thread::Builder::new()
        .name(WORKER_THREAD_NAME.into())
        .spawn_scoped(scope, work)
        .expect("failed to spawn thread")
}

/// Whether a tick or reap step writes what it decides, or only says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effects {
    Write,
    DryRun,
}

impl Effects {
    /// What a `--dry-run` flag asks for.
    pub const fn from_dry_run(dry_run: bool) -> Self {
        if dry_run {
            Self::DryRun
        } else {
            Self::Write
        }
    }
}
