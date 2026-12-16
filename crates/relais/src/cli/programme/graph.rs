//! `relais programme graph <dir>`: the programme's tickets as a dependency
//! graph (f190). It reads only, as `frontier` does. This is the `--once`
//! path: one plain-text frame, no escape sequences, never a prompt.

use std::io::IsTerminal;
use std::path::{Path, PathBuf};

use relais::programme::analysis::{age_secs, Standing};
use relais::programme::graph::{self, GlyphSet, GraphInput, GraphTicket, NodeState};
use relais::programme::herdr::{sessions_from_records, Session};
use relais::programme::launch::record;

use super::{
    now_unix, print_stdout, programme_error, resolve_dir, view_store, CliError, CliOutcome, Fetch,
};

const DEFAULT_WIDTH: usize = 80;
const DEFAULT_HEIGHT: usize = 24;

pub(crate) struct GraphArgs {
    pub dir: PathBuf,
    pub once: bool,
    pub ascii: bool,
    pub width: Option<u16>,
    pub height: Option<u16>,
    pub fetch: Fetch,
}

/// The load failure as the command reports it: what failed, why, and the
/// command that reads the programme without drawing it.
#[derive(Debug)]
struct LoadFailure(String);

impl std::fmt::Display for LoadFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for LoadFailure {}

fn load_failure(dir: &Path, cause: &dyn std::fmt::Display) -> CliError {
    CliError::Operational {
        operation: "programme graph",
        cause: Box::new(LoadFailure(format!(
            "cannot load {}: {cause}\nsee: relais programme show {}",
            dir.display(),
            dir.display()
        ))),
    }
}

/// One dimension of the pane: the flag, then the environment, then the default.
fn dimension(flag: Option<u16>, env: Option<&str>, default: usize) -> usize {
    flag.map(usize::from)
        .or_else(|| env.and_then(|text| text.trim().parse::<usize>().ok()))
        .filter(|size| *size > 0)
        .unwrap_or(default)
}

fn utf8_locale(lookup: &dyn Fn(&str) -> Option<String>) -> bool {
    ["LC_ALL", "LC_CTYPE", "LANG"]
        .into_iter()
        .find_map(|name| lookup(name).filter(|value| !value.is_empty()))
        .is_some_and(|value| {
            let upper = value.to_ascii_uppercase();
            upper.contains("UTF-8") || upper.contains("UTF8")
        })
}

/// ASCII glyphs when asked for by flag or `RELAIS_GRAPH_ASCII=1`, and when
/// the locale is not UTF-8 or `TERM=dumb`.
fn glyph_set(ascii_flag: bool, lookup: &dyn Fn(&str) -> Option<String>) -> GlyphSet {
    let asked = ascii_flag || lookup("RELAIS_GRAPH_ASCII").as_deref() == Some("1");
    let dumb = lookup("TERM").as_deref() == Some("dumb");
    if asked || dumb || !utf8_locale(lookup) {
        GlyphSet::Ascii
    } else {
        GlyphSet::Unicode
    }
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
                Standing::Blocked(_) => NodeState::Blocked,
                Standing::InFlight { .. } | Standing::Held(_) => NodeState::Held,
                Standing::Closed | Standing::OutOfScope => NodeState::Closed,
            },
        },
    }
}

pub(crate) fn graph_command(args: GraphArgs) -> Result<CliOutcome, CliError> {
    let GraphArgs {
        dir,
        once,
        ascii,
        width,
        height,
        fetch,
    } = args;
    let on_terminal = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    if on_terminal && !once && (width.is_some() || height.is_some()) {
        return Err(CliError::Usage {
            detail: "--width and --height need --once".to_string(),
        });
    }
    // holds-until: Phase 2 of f190 adds the full-screen loop; until then a
    // terminal gets the same single frame as `--once`.
    let env = |name: &str| std::env::var(name).ok();
    let size = (
        dimension(width, env("COLUMNS").as_deref(), DEFAULT_WIDTH),
        dimension(height, env("LINES").as_deref(), DEFAULT_HEIGHT),
    );

    let gate = &relais::programme::gitgate::Gate::for_open_files();
    let found = resolve_dir(gate, &dir, fetch).map_err(|e| load_failure(&dir, &e))?;
    let programme = found
        .load(gate)
        .map_err(|e| load_failure(&dir, &programme_error(e)))?;
    let now = now_unix();
    let standings = programme
        .standings(gate, view_store().as_ref(), now)
        .map_err(|e| load_failure(&dir, &programme_error(e)))?;
    let sessions = greenlift_core::paths::state_dir()
        .map(|state| sessions_from_records(&record::launches_dir(&state), now))
        .unwrap_or_default(); // no home directory: no launch can have been recorded
    let repo = programme
        .repo_dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tickets = programme
        .tickets
        .values()
        .map(|ticket| GraphTicket {
            id: ticket.id.clone(),
            name: ticket.name.clone(),
            state: node_state(
                &standings[&ticket.id],
                sessions
                    .get(&(repo.clone(), programme.slug.clone(), ticket.id.clone()))
                    .copied(),
                now,
            ),
            blocked_by: ticket.blocked_by.clone(),
        })
        .collect();
    let input = GraphInput {
        slug: programme.slug.clone(),
        paused: programme
            .paused(gate, chrono::Local::now().date_naive())
            .is_some(),
        tickets,
    };
    let frame = graph::frame(&input, size.0, size.1, glyph_set(ascii, &env))
        .map_err(|e| load_failure(&dir, &e))?;
    print_stdout(&format!("{}\n", frame.to_text()))?;
    Ok(CliOutcome::Accepted)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_string())
        }
    }

    #[test]
    fn the_size_comes_from_the_flag_then_the_environment_then_the_default() {
        assert_eq!(dimension(Some(100), Some("60"), 80), 100);
        assert_eq!(dimension(None, Some("60"), 80), 60);
        assert_eq!(dimension(None, Some("wide"), 80), 80);
        assert_eq!(dimension(None, Some("0"), 24), 24);
        assert_eq!(dimension(None, None, 24), 24);
    }

    #[test]
    fn glyphs_are_unicode_only_on_a_utf8_locale_that_is_not_dumb() {
        let utf8 = env_of(&[("LANG", "en_US.UTF-8")]);
        assert_eq!(glyph_set(false, &utf8), GlyphSet::Unicode);
        assert_eq!(glyph_set(true, &utf8), GlyphSet::Ascii);
        assert_eq!(
            glyph_set(
                false,
                &env_of(&[("LANG", "en_US.utf8"), ("RELAIS_GRAPH_ASCII", "1")])
            ),
            GlyphSet::Ascii
        );
        assert_eq!(
            glyph_set(false, &env_of(&[("LANG", "en_US.UTF-8"), ("TERM", "dumb")])),
            GlyphSet::Ascii
        );
        assert_eq!(
            glyph_set(false, &env_of(&[("LC_ALL", "C"), ("LANG", "en_US.UTF-8")])),
            GlyphSet::Ascii
        );
        assert_eq!(glyph_set(false, &env_of(&[])), GlyphSet::Ascii);
    }

    #[test]
    fn a_ticket_in_flight_with_no_live_session_is_held_not_worked() {
        let held = Standing::InFlight {
            holder: relais::programme::analysis::Holder::Branch {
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
