//! The main-CI part of `relais programme list`: what the guard's cache says
//! about the programme's repository, read from disk only, never the network.

use std::path::Path;

use greenlift_programme::programme::claim;
use greenlift_programme::programme::drive::{programme_dir, short_sha};
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::load::{self, Found};
use greenlift_programme::programme::main_ci::{cached_verdict, Verdict};
use serde_json::{json, Value};

use super::ci_gh::repo_ref_for;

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
    let Ok(repo) = repo_ref_for(&found.repo) else {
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
