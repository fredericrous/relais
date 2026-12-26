//! The main-CI part of `greenlift programme list`: what the guard's cache says
//! about the programme's repository, read from disk only, never the network.

use std::path::Path;

use greenlift_programme::programme::claim;
use greenlift_programme::programme::drive::{programme_dir, short_sha};
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::load::{self, Found};
use greenlift_programme::programme::main_ci::{cached_verdict, Verdict};
use greenlift_programme::programme::par::par_map;
use serde_json::{json, Value};

use crate::cli::outcome::{CliError, CliOutcome};
use greenlift_programme::programme::analysis::{self, Counts};
use std::path::PathBuf;

use super::check::{default_root, fetch_all, OutOfFiles};
use super::ci_gh::repo_ref_for;
use super::{now_unix, print_stdout, programme_error, view_store, view_waits, Fetch, Format};

/// What the cache says about one programme's repository.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum MainCiView {
    Unread,
    Green,
    Suspect,
    Unknown,
    Red {
        since9: String,
        jobs: Vec<String>,
        stuck: bool,
    },
}

impl MainCiView {
    /// The text suffix: a red names its sha and jobs, an unread cache says so,
    /// every other state is silent.
    pub(super) fn suffix(&self) -> String {
        match self {
            Self::Unread => "  main: unread".to_string(),
            Self::Red {
                since9,
                jobs,
                stuck,
            } => {
                let stuck = if *stuck { " (stuck)" } else { "" };
                format!("  main red since {since9}{stuck}: {}", jobs.join(", "))
            }
            Self::Green | Self::Suspect | Self::Unknown => String::new(),
        }
    }

    pub(super) fn json(&self) -> Value {
        let (state, since, jobs) = match self {
            Self::Unread => ("unread", None, Vec::new()),
            Self::Green => ("green", None, Vec::new()),
            Self::Suspect => ("suspect", None, Vec::new()),
            Self::Unknown => ("unknown", None, Vec::new()),
            Self::Red { since9, jobs, .. } => ("red", Some(since9.clone()), jobs.clone()),
        };
        json!({"state": state, "since": since, "jobs": jobs})
    }
}

/// The view for the repository holding `found`, from
/// `<state>/orchestrator/main-ci/<repo_key>.json` and the guard's
/// `main_red_stuck` marker under the programme's state directory.
pub(super) fn main_ci_view(gate: &Gate, state_dir: &Path, found: &Found) -> MainCiView {
    let Ok(repo) = repo_ref_for(gate, &found.repo) else {
        return MainCiView::Unread;
    };
    let cache_dir = state_dir.join("orchestrator").join("main-ci");
    match cached_verdict(&cache_dir, &repo) {
        None => MainCiView::Unread,
        Some(Verdict::Green) => MainCiView::Green,
        Some(Verdict::Suspect { .. }) => MainCiView::Suspect,
        Some(Verdict::Unknown(_)) => MainCiView::Unknown,
        Some(Verdict::Red { since, mut jobs }) => {
            jobs.sort();
            let since9 = short_sha(&since);
            let stuck = is_stuck(gate, state_dir, found, &since9);
            MainCiView::Red {
                since9,
                jobs,
                stuck,
            }
        }
    }
}

/// Whether the guard recorded `since9` as stuck for this programme: its
/// marker file holds a `<repo> <since9>` line.
fn is_stuck(gate: &Gate, state_dir: &Path, found: &Found, since9: &str) -> bool {
    let Ok(common) = load::git_common_dir(gate, &found.repo) else {
        return false;
    };
    let marker =
        programme_dir(state_dir, &claim::repo_key(&common), &found.slug).join("main_red_stuck");
    let Some(name) = found.repo.file_name() else {
        return false;
    };
    let wanted = format!("{} {since9}", name.to_string_lossy());
    std::fs::read_to_string(marker).is_ok_and(|text| text.lines().any(|line| line.trim() == wanted))
}

/// One `list` row: map path, destination, counts, source, status, pause,
/// and main's CI for a map the tick drives.
type ListRow = (
    PathBuf,
    String,
    Counts,
    String,
    &'static str,
    Option<greenlift_programme::programme::pause::Held>,
    Option<MainCiView>,
);

// holds-until: 2027-03-01 — `list` is split into its read, its rows and its print once the fleet-orchestrator tickets settle
pub(crate) fn list_command(
    root: Option<&Path>,
    format: Format,
    fetch: Fetch,
) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let root = match root {
        Some(root) => root.to_path_buf(),
        None => default_root(gate)?,
    };
    // A repository that holds no programme anywhere, as of its last fetch,
    // is neither fetched nor read: most repositories under a root have none.
    let all = load::repositories(&root).map_err(programme_error)?;
    let holds = par_map(&all, |repo| load::may_hold_programmes(gate, repo));
    let repos: Vec<PathBuf> = all
        .into_iter()
        .zip(holds)
        .filter_map(|(repo, holds)| holds.then_some(repo))
        .collect();
    match fetch {
        Fetch::Origin => fetch_all(gate, &repos),
        Fetch::LastFetch => {}
    }
    let mut rows: Vec<ListRow> = Vec::new();
    let mut outcome = CliOutcome::Accepted;
    let mut found_all = Vec::new();
    let mut out_of_files = OutOfFiles::default();
    for (repo, found) in repos
        .iter()
        .zip(par_map(&repos, |repo| load::programmes_of(gate, repo)))
    {
        match found {
            Ok(listed) => {
                for note in &listed.notes {
                    eprintln!("greenlift: {note}");
                }
                // A programme that could not be selected fails the listing's
                // status as the whole repository used to, but not its rows.
                if !listed.unreadable.is_empty() || !listed.out_of_files.is_empty() {
                    outcome = CliOutcome::OperationalFailure;
                }
                out_of_files.extend(&listed.out_of_files);
                found_all.extend(listed.found);
            }
            Err(error) => {
                if !out_of_files.took(&error, repo) {
                    eprintln!("greenlift: {}: {error}", repo.display());
                }
                outcome = CliOutcome::OperationalFailure;
            }
        }
    }
    super::repos::say_absent(&root);
    let store = view_store();
    let waits = view_waits();
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let now = now_unix();
    let today = chrono::Local::now().date_naive();
    let loaded_all = par_map(&found_all, |found| {
        found.load(gate).and_then(|programme| {
            programme
                .standings(gate, store.as_ref(), &waits, now)
                .map(|s| (programme, s))
        })
    });
    for (found, loaded) in found_all.iter().zip(loaded_all) {
        let dir = found.dir();
        match loaded {
            Ok((programme, standings)) => {
                let destination = programme
                    .map
                    .destination
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .to_string();
                rows.push((
                    dir.join(greenlift_programme::programme::model::MAP_FILE),
                    destination,
                    analysis::counts(&standings),
                    found.source.label().to_string(),
                    programme.map.status_label(),
                    programme.paused(gate, today),
                    // Only a map the tick drives is guarded: the rest say nothing.
                    matches!(
                        programme.map.status(),
                        Some(
                            greenlift_programme::programme::model::MapStatus::Approved
                                | greenlift_programme::programme::model::MapStatus::Standing
                        )
                    )
                    .then(|| main_ci_view(gate, &state_dir, found)),
                ));
            }
            Err(error) => {
                if !out_of_files.took(&error, &dir) {
                    eprintln!("greenlift: {}: {error}", dir.display());
                }
                outcome = CliOutcome::OperationalFailure;
            }
        }
    }
    out_of_files.report();
    let out = match format {
        Format::Json => {
            let items: Vec<Value> = rows
                .iter()
                .map(|(path, destination, counts, source, status, paused, main_ci)| {
                    json!({
                        "path": path.display().to_string(),
                        "destination": destination,
                        "open": counts.open,
                        "frontier": counts.frontier,
                        "closed": counts.closed,
                        "source": source,
                        "status": status,
                        "paused": paused.as_ref().map(|held| json!({
                            "reason": held.reason,
                            "until": held.until,
                            "unreadable": held.unreadable,
                        })),
                        "main_ci": main_ci.as_ref().map(MainCiView::json),
                    })
                })
                .collect();
            format!("{}\n", Value::Array(items))
        }
        Format::Text => rows
            .iter()
            .map(|(path, destination, counts, source, status, paused, main_ci)| {
                // A paused programme adds a sixth field: its reason and `until`.
                let pause = paused
                    .as_ref()
                    .map_or_else(String::new, |held| format!("\tpaused: {}", held.line()));
                let main_ci = main_ci
                    .as_ref()
                    .map_or_else(String::new, MainCiView::suffix);
                format!(
                    "{}\t{destination}\topen {} frontier {} closed {}\t{source}\t{status}{pause}{main_ci}\n",
                    path.display(),
                    counts.open,
                    counts.frontier,
                    counts.closed
                )
            })
            .collect(),
    };
    print_stdout(&out)?;
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn red(stuck: bool) -> MainCiView {
        MainCiView::Red {
            since9: "abcdef123".into(),
            jobs: vec!["a".into(), "b".into()],
            stuck,
        }
    }

    #[test]
    fn suffixes_follow_the_state() {
        assert_eq!(red(false).suffix(), "  main red since abcdef123: a, b");
        assert_eq!(
            red(true).suffix(),
            "  main red since abcdef123 (stuck): a, b"
        );
        assert_eq!(MainCiView::Unread.suffix(), "  main: unread");
        assert_eq!(MainCiView::Green.suffix(), "");
        assert_eq!(MainCiView::Suspect.suffix(), "");
    }

    #[test]
    fn json_names_state_since_and_jobs() {
        assert_eq!(
            red(false).json(),
            json!({"state": "red", "since": "abcdef123", "jobs": ["a", "b"]})
        );
        assert_eq!(
            MainCiView::Unread.json(),
            json!({"state": "unread", "since": null, "jobs": []})
        );
    }
}
