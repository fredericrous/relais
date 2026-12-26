//! Where a run started here would work and why, whether copy-on-write
//! seeding works, the in-place runs left unfinished, and whether an
//! external shared-state layer is selected without a client.

use std::path::{Path, PathBuf};

use super::{Finding, Level};
use greenlift_core::paths;
use greenlift_policy::policy::RepoPolicy;

/// What a copy-on-write probe found.
#[derive(Debug, Clone, PartialEq, Eq)]
enum CowProbe {
    Ok,
    Unavailable(String),
    /// Nothing was tried, and why.
    NotProbed(String),
}

/// Everything the workspace finding decides from, gathered by the caller so
/// the finding itself reads no environment (ADR-0008).
struct WorkspaceFacts {
    pub machine: greenlift_policy::policy::WorkspaceMode,
    pub env_workspace: Option<String>,
    pub ci: Option<String>,
    pub repo_opts_out_of_in_place: bool,
    pub linked_worktree: Option<bool>,
}

/// The interrupted in-place runs found in the repository's worktrees, and
/// the places that could not be searched: a git directory that cannot be
/// read is not a clean one.
#[derive(Debug, Default)]
struct LeftoverScan {
    /// `(run, worktree)`.
    pub runs: Vec<(String, PathBuf)>,
    pub unreadable: Vec<String>,
}

/// A failing finding when `machine.toml` selects an external shared-state
/// layer and this build links no client (`client_linked`); `None`
/// otherwise, so a single node's report is unchanged. The commands that
/// read the machine settings refuse in that state, and this is where it is
/// explained.
pub fn shared_state_finding(machine_toml: &Path, client_linked: bool) -> Option<Finding> {
    use crate::shared_state::{selection_at, Selection, SharedStateError};
    if selection_at(machine_toml) != Selection::External || client_linked {
        return None;
    }
    Some(Finding {
        component: "shared_state",
        level: Level::Fail,
        detail: SharedStateError::ExternalAbsent {
            machine_toml: machine_toml.to_path_buf(),
        }
        .to_string(),
    })
}

/// A warning when `machine.toml` sets `tick = "pane"` and the launchd
/// watcher's plist is installed anyway: that tick starts sessions that
/// fail to reach the LAN API proxy. `None` otherwise.
pub fn pane_watcher_finding(machine_toml: &Path, home: &Path) -> Option<Finding> {
    use greenlift_policy::policy::TickMode;
    if crate::install::watcher::tick_mode(machine_toml) != Ok(TickMode::Pane) {
        return None;
    }
    let plist = crate::install::watcher::plist_path(home);
    if !matches!(
        crate::install::watcher::present(&plist),
        crate::install::watcher::Present::Ours(_)
    ) {
        return None;
    }
    Some(Finding {
        component: "tick_setting",
        level: Level::Warn,
        detail: format!(
            "{} sets tick = \"pane\", but the launchd watcher {} is installed; its sessions fail to reach the LAN API proxy. Remove it: greenlift uninstall --watcher --write",
            machine_toml.display(),
            plist.display()
        ),
    })
}

/// Where a run started from here would work, why, whether copy-on-write
/// seeding is available, and any in-place run left unfinished. A left run
/// or a seed that cannot clone is a warning that names its fix.
fn workspace_finding(facts: &WorkspaceFacts, cow: &CowProbe, scan: &LeftoverScan) -> Finding {
    use greenlift_admission::workspace::reuse::{resolve, ModeInputs, ModeRefusal, Workspace};
    let inputs = ModeInputs {
        flag: None,
        env_workspace: facts.env_workspace.as_deref(),
        ci: facts.ci.as_deref(),
        machine: facts.machine,
        repo_opts_out_of_in_place: facts.repo_opts_out_of_in_place,
        linked_worktree: facts.linked_worktree,
    };
    let ci_on = facts
        .ci
        .as_deref()
        .is_some_and(|v| !matches!(v.trim(), "" | "0" | "false"));
    let mode = match resolve(inputs) {
        Ok(mode) => mode,
        Err(ModeRefusal::Unknown(value)) => {
            return Finding {
                component: "workspace",
                level: Level::Warn,
                detail: format!(
                    "GREENLIFT_WORKSPACE={value} is none of auto, fork, in-place, isolated; `greenlift run` refuses it"
                ),
            };
        }
        Err(other) => {
            return Finding {
                component: "workspace",
                level: Level::Warn,
                detail: format!("{other:?}"),
            };
        }
    };
    let why = if ci_on {
        "CI is set".to_string()
    } else if let Some(value) = facts.env_workspace.as_deref() {
        format!("GREENLIFT_WORKSPACE={value}")
    } else if facts.machine == greenlift_policy::policy::WorkspaceMode::Isolated {
        "machine.toml [workspace] mode".to_string()
    } else if mode == Workspace::InPlace {
        "a linked worktree".to_string()
    } else if facts.linked_worktree == Some(true) && facts.repo_opts_out_of_in_place {
        "this repository sets [workspace] in_place = false".to_string()
    } else {
        "a primary checkout".to_string()
    };
    let mut level = Level::Ok;
    let mut detail = format!("{} ({why})", mode.as_str());
    if mode == Workspace::Isolated {
        detail.push_str("; no dependencies are seeded");
    } else {
        match cow {
            CowProbe::Ok => detail.push_str("; copy-on-write ok"),
            CowProbe::Unavailable(reason) => {
                level = Level::Warn;
                detail.push_str(&format!(
                    "; copy-on-write unavailable ({reason}), so setup runs in full; put GREENLIFT_STATE_DIR on the repository's volume"
                ));
            }
            CowProbe::NotProbed(reason) => {
                detail.push_str(&format!("; copy-on-write not probed ({reason})"));
            }
        }
    }
    for (run, path) in &scan.runs {
        level = Level::Warn;
        detail.push_str(&format!(
            "\nrun {run} was interrupted in {}: greenlift resume --retire {run}",
            path.display()
        ));
    }
    for problem in &scan.unreadable {
        level = Level::Warn;
        detail.push_str(&format!("\ncould not look for interrupted runs: {problem}"));
    }
    Finding {
        component: "workspace",
        level,
        detail,
    }
}

/// The first regular file of the repository's top level: something to clone
/// when probing, since a probe clones one existing file and writes nothing
/// to the repository.
fn probe_sample(repo_dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(repo_dir)
        .ok()?
        .flatten()
        .find(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
}

/// Gather the facts from the machine and the repository, then decide.
pub(super) fn workspace_finding_on_disk(
    repo_dir: &Path,
    machine: greenlift_policy::policy::WorkspaceMode,
    policy: Option<&RepoPolicy>,
) -> Finding {
    let cow = match paths::state_dir() {
        Err(e) => CowProbe::NotProbed(e.to_string()),
        Ok(state) if !state.is_dir() => {
            CowProbe::NotProbed("the state directory does not exist yet".into())
        }
        Ok(state) => match probe_sample(repo_dir) {
            None => CowProbe::NotProbed("the repository has no file at its top level".into()),
            Some(sample) => match greenlift_core::fsclone::probe(&sample, &state) {
                Ok(()) => CowProbe::Ok,
                Err(e) => CowProbe::Unavailable(e.to_string()),
            },
        },
    };
    let facts = WorkspaceFacts {
        machine,
        env_workspace: std::env::var("GREENLIFT_WORKSPACE").ok(),
        ci: std::env::var("CI").ok(),
        repo_opts_out_of_in_place: policy.is_some_and(|p| p.workspace.in_place == Some(false)),
        linked_worktree: greenlift_verify::repo::is_linked_worktree(repo_dir),
    };
    let mut scan = LeftoverScan::default();
    match greenlift_admission::workspace::worktree_paths(repo_dir) {
        Ok(paths) => {
            for path in paths {
                match greenlift_admission::workspace::inplace::git_dir(&path).and_then(|git_dir| {
                    greenlift_admission::workspace::inplace::leftover_markers(&git_dir)
                }) {
                    Ok(left) => {
                        scan.runs
                            .extend(left.markers.into_iter().map(|m| (m.run, path.clone())));
                        scan.unreadable
                            .extend(left.unreadable.into_iter().map(|bad| {
                                format!(
                                    "{}: marker cannot be read ({})",
                                    bad.path.display(),
                                    bad.why
                                )
                            }));
                    }
                    Err(e) => scan.unreadable.push(format!("{}: {e}", path.display())),
                }
            }
        }
        Err(e) => scan.unreadable.push(format!("{}: {e}", repo_dir.display())),
    }
    workspace_finding(&facts, &cow, &scan)
}

#[cfg(test)]
mod tests {
    use super::super::DoctorReport;
    use super::*;

    fn workspace_facts() -> WorkspaceFacts {
        WorkspaceFacts {
            machine: greenlift_policy::policy::WorkspaceMode::Auto,
            env_workspace: None,
            ci: None,
            repo_opts_out_of_in_place: false,
            linked_worktree: Some(false),
        }
    }

    /// A primary checkout forks; a linked worktree is edited in place; and
    /// each says why, so the line explains itself on a machine nobody set up.
    #[test]
    fn the_workspace_line_names_the_mode_and_why() {
        let primary =
            workspace_finding(&workspace_facts(), &CowProbe::Ok, &LeftoverScan::default());
        assert_eq!(primary.level, Level::Ok);
        assert_eq!(
            primary.detail,
            "fork (a primary checkout); copy-on-write ok"
        );

        let linked = WorkspaceFacts {
            linked_worktree: Some(true),
            ..workspace_facts()
        };
        assert_eq!(
            workspace_finding(&linked, &CowProbe::Ok, &LeftoverScan::default()).detail,
            "in_place (a linked worktree); copy-on-write ok"
        );

        let opted_out = WorkspaceFacts {
            repo_opts_out_of_in_place: true,
            ..linked
        };
        assert_eq!(
            workspace_finding(&opted_out, &CowProbe::Ok, &LeftoverScan::default()).detail,
            "fork (this repository sets [workspace] in_place = false); copy-on-write ok"
        );
    }

    /// CI and the environment variable isolate, and the line says which did.
    #[test]
    fn ci_and_the_environment_are_named_as_the_reason_for_isolation() {
        let ci = WorkspaceFacts {
            ci: Some("true".into()),
            ..workspace_facts()
        };
        let finding = workspace_finding(&ci, &CowProbe::Ok, &LeftoverScan::default());
        assert_eq!(finding.level, Level::Ok);
        assert_eq!(
            finding.detail,
            "isolated (CI is set); no dependencies are seeded"
        );

        let env = WorkspaceFacts {
            env_workspace: Some("isolated".into()),
            ..workspace_facts()
        };
        assert_eq!(
            workspace_finding(&env, &CowProbe::Ok, &LeftoverScan::default()).detail,
            "isolated (GREENLIFT_WORKSPACE=isolated); no dependencies are seeded"
        );

        let machine = WorkspaceFacts {
            machine: greenlift_policy::policy::WorkspaceMode::Isolated,
            ..workspace_facts()
        };
        assert_eq!(
            workspace_finding(&machine, &CowProbe::Ok, &LeftoverScan::default()).detail,
            "isolated (machine.toml [workspace] mode); no dependencies are seeded"
        );

        let bad = WorkspaceFacts {
            env_workspace: Some("everywhere".into()),
            ..workspace_facts()
        };
        let finding = workspace_finding(&bad, &CowProbe::Ok, &LeftoverScan::default());
        assert_eq!(finding.level, Level::Warn);
        assert!(
            finding.detail.contains("GREENLIFT_WORKSPACE=everywhere"),
            "{}",
            finding.detail
        );
    }

    /// A seed that cannot clone is a warning that names its fix; one not
    /// probed is information, not a warning; an isolated run never needs it.
    #[test]
    fn a_workspace_that_cannot_clone_warns_and_names_the_fix() {
        let finding = workspace_finding(
            &workspace_facts(),
            &CowProbe::Unavailable("another volume".into()),
            &LeftoverScan::default(),
        );
        assert_eq!(finding.level, Level::Warn);
        assert!(
            finding.detail.contains("another volume"),
            "{}",
            finding.detail
        );
        assert!(
            finding
                .detail
                .contains("GREENLIFT_STATE_DIR on the repository's volume"),
            "{}",
            finding.detail
        );
        let unprobed = workspace_finding(
            &workspace_facts(),
            &CowProbe::NotProbed("the state directory does not exist yet".into()),
            &LeftoverScan::default(),
        );
        assert_eq!(unprobed.level, Level::Ok);

        let isolated = WorkspaceFacts {
            ci: Some("1".into()),
            ..workspace_facts()
        };
        assert_eq!(
            workspace_finding(
                &isolated,
                &CowProbe::Unavailable("x".into()),
                &LeftoverScan::default()
            )
            .level,
            Level::Ok,
            "isolation never clones, so an unavailable clone costs nothing"
        );
    }

    /// An interrupted in-place run is a warning that names the exact command,
    /// in the text report and in `--json`.
    #[test]
    fn an_interrupted_in_place_run_is_a_warning_with_the_retire_command() {
        let leftovers = LeftoverScan {
            runs: vec![("run-65dc-1".to_string(), PathBuf::from("/work/wt-a"))],
            unreadable: Vec::new(),
        };
        let finding = workspace_finding(&workspace_facts(), &CowProbe::Ok, &leftovers);
        assert_eq!(finding.level, Level::Warn);
        let sentence =
            "run run-65dc-1 was interrupted in /work/wt-a: greenlift resume --retire run-65dc-1";
        assert!(finding.detail.contains(sentence), "{}", finding.detail);
        let report = DoctorReport {
            findings: vec![finding],
        };
        assert!(report.render().contains(sentence), "{}", report.render());
        let json = serde_json::to_value(&report).expect("serializes");
        assert_eq!(json["findings"][0]["component"], "workspace");
        assert_eq!(json["findings"][0]["level"], "warn");
    }

    /// A worktree whose git directory cannot be read is a warning, not a
    /// clean bill: the scan did not see it.
    #[test]
    fn an_unreadable_worktree_is_a_warning_not_a_clean_scan() {
        let scan = LeftoverScan {
            runs: Vec::new(),
            unreadable: vec!["/work/wt-b: not a git repository".to_string()],
        };
        let finding = workspace_finding(&workspace_facts(), &CowProbe::Ok, &scan);
        assert_eq!(finding.level, Level::Warn);
        assert!(
            finding.detail.contains("/work/wt-b: not a git repository"),
            "{}",
            finding.detail
        );
    }
}
