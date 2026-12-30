// holds-until: 2027-03-31 — directory package kept whole until relais-modularise splits it
//! Environment diagnosis (SPEC §3: `greenlift doctor`).
//!
//! Checks the directories in effect, git, the Claude Code binary and its
//! capability report, the greentopo/amont/greenbelay integrations *at the
//! modes this repository declares*, policy files, the ledger, the
//! artifact registry and the coordinator socket. Findings distinguish
//! hard blockers from warnings; nothing here repairs anything by itself,
//! and a missing optional integration is reported, not counted as fine.
//!
//! Doctor is also where the product admits what it does not do: a turn
//! ceiling the installed harness cannot take, and the standing of the
//! `[trials]` envelope — off, or on with what it will and will not draw.

mod effort;
mod environment;
mod hooks;
mod local_state;
mod machine;
mod repository;
pub mod state_health;
mod tick;
pub use tick::{unmigrated_state, Driving, Unmigrated};
mod workspace;

pub use effort::{
    effort_finding, effort_template, effort_template_for, policy_models, CliEffortProbe,
};
pub use hooks::plugin_finding;
pub use local_state::count_strays;
pub use repository::setup_finding;
pub use workspace::{pane_watcher_finding, shared_state_finding};

use serde::Serialize;
use std::path::Path;

use greenlift_core::paths;
use greenlift_policy::policy::{EffortSettings, MachineSettings, RepoPolicy};
use local_state::PricingConfig;

/// How bad one finding is. An enum rather than a string plus a parallel
/// `ok` flag: the two disagreed (an `ok: true` line at `warn`, an
/// `ok: false` one at `ok`), and `render` fell through `_ => "✗"` for
/// anything it did not recognise while `failed()` compared against the
/// literal `"fail"` — so a typo would have been rendered as a blocker and
/// counted as a pass (C5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Checked, and nothing to do.
    Ok,
    /// A gap worth seeing. Never counted as a pass, never a blocker.
    Warn,
    /// Execution is blocked until this is fixed.
    Fail,
}

impl Level {
    /// The mark `render` prints, one per variant.
    pub fn mark(self) -> &'static str {
        match self {
            Level::Ok => "✓",
            Level::Warn => "!",
            Level::Fail => "✗",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    pub component: &'static str,
    pub level: Level,
    pub detail: String,
}

impl Finding {
    /// Whether this finding is a passed check. Derived from `level`, not
    /// stored beside it: one of the two used to be wrong.
    pub fn ok(&self) -> bool {
        self.level == Level::Ok
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DoctorReport {
    pub findings: Vec<Finding>,
}

impl DoctorReport {
    pub fn failed(&self) -> bool {
        self.findings
            .iter()
            .any(|finding| finding.level == Level::Fail)
    }

    pub fn render(&self) -> String {
        let mut out = String::from("greenlift doctor\n");
        for finding in &self.findings {
            let mut lines = finding.detail.lines();
            out.push_str(&format!(
                " {} {:<12} {}\n",
                finding.level.mark(),
                finding.component,
                lines.next().unwrap_or_default()
            ));
            // A detail of several lines lines up under its first, so the
            // block reads as one finding and no line outgrows 80 columns.
            for line in lines {
                match line.is_empty() {
                    true => out.push('\n'),
                    false => out.push_str(&format!("{:16}{line}\n", "")),
                }
            }
        }
        if self.failed() {
            out.push_str("\nfix the ✗ findings before running tasks\n");
        }
        out
    }
}

/// Columns a finding's detail may use: `render` puts 16 of the 80 in
/// front of it.
pub(super) const DETAIL_COLUMNS: usize = 62;

/// An invalid machine.toml is a failure that names the offending key.
fn machine_invalid_finding(error: &dyn std::fmt::Display) -> Finding {
    Finding {
        component: "machine.toml",
        level: Level::Fail,
        detail: error.to_string(),
    }
}

/// Probe the environment relative to one repository directory (the cwd in
/// practice) and the machine-owned settings.
///
/// `plugin` is the one `claude plugin list --json` reading of this run, so
/// the `plugin` finding and `doctor --json`'s integration object cannot
/// disagree.
pub fn doctor(
    repo_dir: &Path,
    plugin: Result<crate::install::plugin::Installed, crate::install::plugin::PluginError>,
    driving: &dyn Fn() -> Driving,
) -> DoctorReport {
    // No home directory is a fact about the machine, not a doctor
    // failure: every finding that needs one reports its own absence, and
    // `paths::home_dir`'s error is already surfaced by the findings that
    // depend on it.
    let home = paths::home_dir().ok();
    let mut findings = environment::directory_findings();
    if let Ok(state) = paths::state_dir() {
        findings.extend(hooks::hook_worktrees_finding(&state));
    }

    findings.extend(environment::git_findings());

    let (claude_code, cli_probe) = effort::claude_code_findings();
    findings.push(claude_code);

    findings.extend(rename_findings(repo_dir));

    let policy_path = greenlift_core::paths::policy_file(repo_dir);
    let policy = match std::fs::read_to_string(&policy_path) {
        Err(_) => {
            findings.push(Finding {
                component: "greenlift.toml",
                level: Level::Fail,
                detail: format!(
                    "no greenlift.toml in {} (searched upward to the repository root) — run `greenlift init` there",
                    repo_dir.display()
                ),
            });
            None
        }
        Ok(text) => match RepoPolicy::from_toml_str(&text) {
            Ok(policy) => {
                let models = policy
                    .models
                    .keys()
                    .map(|tier| tier.as_str())
                    .collect::<Vec<_>>()
                    .join(",");
                findings.push(Finding {
                    component: "greenlift.toml",
                    level: Level::Ok,
                    detail: format!(
                        "valid; models configured: {}",
                        if models.is_empty() { "none" } else { &models }
                    ),
                });
                if !policy.verification.profiles.is_empty() {
                    findings.push(Finding {
                        component: "verify",
                        level: Level::Ok,
                        detail: format!(
                            "{} verification profile(s): {}",
                            policy.verification.profiles.len(),
                            policy
                                .verification
                                .profiles
                                .keys()
                                .cloned()
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                    });
                } else {
                    findings.push(Finding {
                        component: "verify",
                        level: Level::Fail,
                        detail: "no verification profiles; acceptance has nothing to run".into(),
                    });
                }
                if let Some(finding) =
                    setup_finding(&policy, &greenlift_verify::repo::lockfiles(repo_dir))
                {
                    findings.push(finding);
                }
                Some(policy)
            }
            Err(e) => {
                findings.push(Finding {
                    component: "greenlift.toml",
                    level: Level::Fail,
                    detail: e.to_string(),
                });
                None
            }
        },
    };

    // Integrations are judged at the declared modes, not probed blindly:
    // a repository that says `greentopo = "off"` is not broken for not
    // having greentopo installed (SPEC §5).
    match &policy {
        Some(policy) => {
            for (name, dependency) in policy.integrations.entries() {
                findings.push(repository::integration_finding(
                    name,
                    greenlift_policy::tooling::default_bin(name),
                    dependency,
                    &|bin| greenlift_policy::tooling::binary_available(bin),
                    &|bin| greenlift_policy::tooling::not_runnable_on_path(bin),
                    &|bin| greenlift_policy::tooling::integration_version(bin),
                ));
            }
        }
        None => findings.push(Finding {
            component: "integrations",
            level: Level::Warn,
            detail: "no readable greenlift.toml, so the declared integration modes are unknown \
                     and nothing was probed"
                .into(),
        }),
    }

    // Without a home directory none of the machine-local paths resolve.
    // That is already the `home` finding above; here each dependent check
    // says it could not run rather than inventing a path.
    let mut pricing = PricingConfig::Unread;
    // What the catalog resolves from; a machine.toml that is absent or
    // invalid states no effort fact, which is how the finding reads it.
    let mut effort_settings = EffortSettings::default();
    let mut max_effort = greenlift_policy::policy::RoutingSettings::default().max_effort;
    let mut machine_workspace = greenlift_policy::policy::WorkspaceMode::default();
    match paths::machine_settings_path() {
        Err(e) => findings.push(Finding {
            component: "machine.toml",
            level: Level::Fail,
            detail: e.to_string(),
        }),
        Ok(machine_path) => match std::fs::read_to_string(&machine_path) {
            Err(_) => findings.push(Finding {
                component: "machine.toml",
                level: Level::Warn,
                detail: format!(
                    "{} does not exist; every run will be blocked on the missing trust grant",
                    machine_path.display()
                ),
            }),
            // `from_toml_str` validates the ceilings and every grant's
            // reviewer and date (P10), so an invalid grant is named here
            // rather than counted among the valid ones.
            Ok(text) => match MachineSettings::from_toml_str(&text) {
                Ok(settings) => {
                    findings.push(Finding {
                        component: "machine.toml",
                        level: Level::Ok,
                        detail: format!(
                            "valid; {} repository grant(s), {} legacy trust grant(s)",
                            settings.trust_repos.len(),
                            settings.trust.len()
                        ),
                    });
                    effort_settings = settings.efforts.clone();
                    machine_workspace = settings.workspace.mode;
                    max_effort = settings.routing.max_effort.clone();
                    findings.extend(machine::sandbox_finding(&settings));
                    findings.extend(machine::permissions_finding(&settings));
                    findings.extend(machine::host_findings(&settings));
                    findings.extend(machine::disk_findings_here(&settings, repo_dir));
                    pricing = PricingConfig::of(&settings);
                    findings.push(repository::trust_finding(
                        policy.as_ref(),
                        &settings,
                        repo_dir,
                    ));
                    findings.extend(repository::grant_history_findings(
                        policy.as_ref(),
                        repo_dir,
                    ));
                    findings.push(repository::trials_finding(
                        &settings,
                        policy.as_ref(),
                        repo_dir,
                    ));
                    findings.push(hooks::hook_timeout_finding(
                        hooks::merged_roots(repo_dir, home.as_deref()),
                        &settings.admission,
                    ));
                }
                Err(e) => findings.push(machine_invalid_finding(&e)),
            },
        },
    }

    if let Some(policy) = &policy {
        findings.push(effort_finding(
            &policy.models.values().cloned().collect::<Vec<_>>(),
            &cli_probe,
            &effort_settings,
            &max_effort,
        ));
    }
    findings.push(local_state::ledger_finding());
    findings.extend(local_state::model_findings(&pricing));
    findings.push(local_state::registry_finding());
    findings.push(local_state::worktrees_finding_on_disk());
    findings.push(workspace::workspace_finding_on_disk(
        repo_dir,
        machine_workspace,
        policy.as_ref(),
    ));
    findings.push(local_state::strays_finding_on_disk());
    findings.push(local_state::coordinator_finding());
    let state = paths::state_dir().ok();
    findings.push(tick::tick_finding(
        state
            .as_deref()
            .map(greenlift_programme::programme::watch::resume::watch_dir)
            .as_deref(),
        std::time::SystemTime::now(),
        state
            .as_deref()
            .and_then(greenlift_programme::programme::orchestrator::stopped)
            .as_ref(),
        driving,
        unmigrated_state().as_ref(),
    ));
    findings.push(plugin_finding(plugin));
    findings.push(hooks::hook_live_finding(hooks::merged_roots(
        repo_dir,
        home.as_deref(),
    )));
    findings.extend(hooks::hook_wiring_finding(hooks::merged_roots(
        repo_dir,
        home.as_deref(),
    )));

    DoctorReport { findings }
}

/// What the relais -> greenlift rename still leaves on this machine and in
/// this repository: relais directories and greenbelay state `greenlift
/// migrate` has not moved, or an old name that came back, a
/// `relais.toml` that a `greenlift.toml` shadows, and `RELAIS_*` variables,
/// which greenlift never reads. Warnings: each is a step of the rename
/// window, not a broken install.
fn rename_findings(repo_dir: &std::path::Path) -> Vec<Finding> {
    let mut findings = Vec::new();
    // A run with either directory relocated is a scratch world (a test, a
    // release scenario): the person's home is not its business.
    let relocated = [
        greenlift_core::paths::CONFIG_DIR_ENV,
        greenlift_core::paths::STATE_DIR_ENV,
    ]
    .iter()
    .any(|name| greenlift_core::paths::dir_override(name).is_some());
    let pending = greenlift_core::paths::home_dir()
        .ok()
        .filter(|_| !relocated)
        .map(|home| {
            let layout =
                crate::migrate::Layout::under(&home).with_env(&|name| std::env::var_os(name));
            crate::migrate::not_ready(&layout)
        })
        .unwrap_or_default();
    for detail in pending {
        findings.push(Finding {
            component: "migrate",
            level: Level::Warn,
            detail,
        });
    }
    if let Some(stale) = greenlift_core::paths::shadowed_policy_file(repo_dir) {
        findings.push(Finding {
            component: "greenlift.toml",
            level: Level::Warn,
            detail: format!(
                "{} is never read: greenlift.toml beside it wins; remove it once nothing reads relais.toml",
                stale.display()
            ),
        });
    }
    let unread = legacy_env_names(std::env::vars_os().map(|(name, _)| name));
    if !unread.is_empty() {
        findings.push(Finding {
            component: "environment",
            level: Level::Warn,
            detail: format!("greenlift never reads {}", unread.join(", ")),
        });
    }
    findings
}

/// Each set `RELAIS_*` variable with the `GREENLIFT_*` name that replaced it,
/// sorted; the values are never read.
pub(crate) fn legacy_env_names(names: impl Iterator<Item = std::ffi::OsString>) -> Vec<String> {
    let mut out: Vec<String> = names
        .filter_map(|name| name.into_string().ok())
        .filter_map(|name| {
            name.strip_prefix("RELAIS_")
                .map(|rest| format!("{name} (now GREENLIFT_{rest})"))
        })
        .collect();
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `RELAIS_*` variable is never read after the rename; doctor names
    /// each one with the name that replaced it, and nothing else.
    #[test]
    fn set_relais_variables_are_named_with_their_replacements() {
        let names = [
            "PATH",
            "RELAIS_STATE_DIR",
            "GREENLIFT_HERDR",
            "RELAIS_HERDR",
        ]
        .map(std::ffi::OsString::from);
        assert_eq!(
            legacy_env_names(names.into_iter()),
            vec![
                "RELAIS_HERDR (now GREENLIFT_HERDR)".to_string(),
                "RELAIS_STATE_DIR (now GREENLIFT_STATE_DIR)".to_string(),
            ]
        );
    }

    /// `render` used to fall through `_ => "✗"`, so a level it did not
    /// recognise printed as a blocker while `failed()` ignored it. The
    /// enum makes the two agree by construction.
    #[test]
    fn every_level_renders_as_its_own_mark() {
        let marks: Vec<&str> = [Level::Ok, Level::Warn, Level::Fail]
            .iter()
            .map(|level| level.mark())
            .collect();
        assert_eq!(marks, vec!["✓", "!", "✗"]);
        let report = DoctorReport {
            findings: vec![
                Finding {
                    component: "a",
                    level: Level::Ok,
                    detail: "fine".into(),
                },
                Finding {
                    component: "b",
                    level: Level::Warn,
                    detail: "a gap".into(),
                },
            ],
        };
        assert!(!report.failed(), "a warning is not a blocker");
        let rendered = report.render();
        assert!(rendered.contains("✓ a"), "{rendered}");
        assert!(rendered.contains("! b"), "{rendered}");
        assert!(!rendered.contains("fix the ✗"), "{rendered}");
        // The JSON form carries the level as the same three words the
        // text form is built from.
        let json = serde_json::to_string(&report).expect("serializes");
        assert!(json.contains("\"level\":\"ok\""), "{json}");
        assert!(json.contains("\"level\":\"warn\""), "{json}");
    }

    #[test]
    fn an_invalid_holdout_attach_fails_the_machine_toml_finding() {
        let error = MachineSettings::from_toml_str(
            "schema_version = 1\n[holdouts]\nstore = \"s\"\n[holdouts.r.x]\npath = \"p\"\n\
             overlay = \"o\"\ncommand = { argv = [\"true\"], junit = \"j.xml\" }\n\
             [holdouts.r.x.attach]\ntask_types = [\"bogus\"]\npaths = [\"src\"]\n",
        )
        .expect_err("a bogus task type is refused");
        let finding = machine_invalid_finding(&error);
        assert_eq!(finding.component, "machine.toml");
        assert_eq!(finding.level, Level::Fail);
        for needle in [
            "[holdouts.r.x].attach.task_types",
            "review-fix",
            "mechanical",
        ] {
            assert!(finding.detail.contains(needle), "{}", finding.detail);
        }
    }
}
