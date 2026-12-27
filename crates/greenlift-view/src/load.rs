//! Reads one programme into the model a view draws: its map, the tickets'
//! standings and the launch records of the sessions that work them. What only
//! the caller has (fetching origin, the claim store, the cached `waits_on`
//! answers, the clock, the pause's date) comes in as [`Sources`].

use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;

use greenlift_programme::programme::analysis::{age_secs, Standing};
use greenlift_programme::programme::claim;
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::herdr::{sessions_from_records, Session};
use greenlift_programme::programme::launch::record;
use greenlift_programme::programme::load::{Found, Programme, ProgrammeError};
use greenlift_programme::programme::waits::Waits;

use crate::model::{GraphInput, GraphTicket, NodeState};

/// What the loader is handed by the program that runs it, each asked for at
/// the moment the load needs it.
pub struct Sources<'a, E> {
    /// Locates the programme's directory and says where to read it from.
    pub resolve: &'a dyn Fn(&Gate, &Path) -> Result<Found, E>,
    /// The claim store, `None` when none can have been written.
    pub claims: &'a dyn Fn() -> Option<claim::Store>,
    pub waits: &'a dyn Fn() -> Waits,
    /// Unix seconds.
    pub now: &'a dyn Fn() -> i64,
    /// Whether the programme's pause holds today.
    pub paused: &'a dyn Fn(&Gate, &Programme) -> bool,
}

/// Why a programme could not be loaded.
#[derive(Debug)]
pub enum LoadError<E> {
    /// What [`Sources::resolve`] refused.
    Resolve(E),
    Programme(ProgrammeError),
    /// This ticket has no standing.
    NoStanding(String),
}

/// A programme read for a view, and the paths whose change makes it stale.
pub struct Loaded {
    pub input: GraphInput,
    /// What the unix viewer stats to know when to reload.
    #[cfg(unix)]
    pub watched: Vec<PathBuf>,
}

/// A ticket is worked when its newest launch record is not dead; one held
/// by a branch or claim with no live session is only held.
fn node_state(standing: &Standing, session: Option<Session>, now: i64) -> NodeState {
    match standing {
        Standing::Closed => NodeState::Closed,
        Standing::OutOfScope => NodeState::OutOfScope,
        open => match session.filter(|session| !session.dead) {
            Some(live) => NodeState::Worked {
                age_secs: age_secs(now, live.launched_at),
            },
            None => match open {
                Standing::Frontier => NodeState::Ready,
                Standing::Blocked(_) | Standing::Waiting(_) => NodeState::Blocked,
                Standing::InFlight { .. } | Standing::Held(_) | Standing::Review(_) => {
                    NodeState::Held
                }
                Standing::Closed | Standing::OutOfScope => NodeState::Closed,
            },
        },
    }
}

/// Loads the programme in `dir`.
pub fn load_graph<E>(dir: &Path, sources: &Sources<'_, E>) -> Result<Loaded, LoadError<E>> {
    let gate = &Gate::for_open_files();
    let found = (sources.resolve)(gate, dir).map_err(LoadError::Resolve)?;
    let programme = found.load(gate).map_err(LoadError::Programme)?;
    let now = (sources.now)();
    let standings = programme
        .standings(gate, (sources.claims)().as_ref(), &(sources.waits)(), now)
        .map_err(LoadError::Programme)?;
    let state = greenlift_core::paths::state_dir().ok(); // no home directory: no launch or claim can have been recorded
    let sessions = state
        .as_deref()
        .map(|state| sessions_from_records(&record::launches_dir(state), now))
        .unwrap_or_default();
    let repo = programme
        .repo_dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut tickets = Vec::new();
    for ticket in programme.tickets.values() {
        let Some(standing) = standings.get(&ticket.id) else {
            return Err(LoadError::NoStanding(ticket.id.clone()));
        };
        tickets.push(GraphTicket {
            id: ticket.id.clone(),
            name: ticket.name.clone(),
            state: node_state(
                standing,
                sessions
                    .get(&(repo.clone(), programme.slug.clone(), ticket.id.clone()))
                    .copied(),
                now,
            ),
            blocked_by: ticket.blocked_by.clone(),
            hold: None,
        });
    }
    let input = GraphInput {
        slug: programme.slug.clone(),
        paused: (sources.paused)(gate, &programme),
        tickets,
    };
    #[cfg(unix)]
    let mut watched: Vec<PathBuf> = Vec::new();
    #[cfg(unix)]
    if let Ok(common) =
        greenlift_programme::programme::load::git_common_dir(gate, &programme.repo_dir)
    {
        watched.push(common.join("FETCH_HEAD"));
    }
    #[cfg(unix)]
    if let Some(state) = &state {
        watched.push(state.join("claims"));
        watched.push(record::launches_dir(state));
    }
    Ok(Loaded {
        input,
        #[cfg(unix)]
        watched,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ticket_in_flight_with_no_live_session_is_held_not_worked() {
        let held = Standing::InFlight {
            holder: greenlift_programme::programme::analysis::Holder::Branch {
                branch: "prog/p/t1".to_string(),
                last_commit_unix: 0,
            },
        };
        let dead = Session {
            dead: true,
            launched_at: 100,
        };
        let live = Session {
            dead: false,
            launched_at: 100,
        };
        assert_eq!(node_state(&held, None, 1000), NodeState::Held);
        assert_eq!(node_state(&held, Some(dead), 1000), NodeState::Held);
        assert_eq!(
            node_state(&held, Some(live), 1000),
            NodeState::Worked { age_secs: 900 }
        );
        assert_eq!(
            node_state(&Standing::Closed, Some(live), 1000),
            NodeState::Closed
        );
        assert_eq!(
            node_state(&Standing::Frontier, None, 1000),
            NodeState::Ready
        );
        assert_eq!(
            node_state(&Standing::Blocked(vec![]), None, 1000),
            NodeState::Blocked
        );
    }
}
