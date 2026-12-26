//! What this repository's declaration asks of the machine and is granted
//! by it: the integrations at their declared modes, the trust grant, the
//! runs legacy grants admitted, a pending command change, the setup step
//! and the `[trials]` envelope.

use std::path::Path;

use super::{Finding, Level};
use crate::runner::live_trial;
use greenlift_core::paths;
use greenlift_ledger::Ledger;
use greenlift_policy::policy::{
    Dependency, DependencyMode, MachineSettings, RepoPolicy, TrialEnvelope,
};

/// One integration, judged at the mode the repository declared for it
/// (SPEC §5). A missing *required* integration blocks execution, so it
/// is a ✗; a missing *optional* one is a gap that appears explicitly and
/// is never counted as a passed check; `off` is not probed at all, and
/// the line says so rather than leaving the reader to guess.
///
/// `available`, `not_runnable` (the binary is found in some form but is
/// not a runnable file: a dangling link, a directory) and `version` are
/// injected so the rules are testable without a binary on PATH.
pub(super) fn integration_finding(
    name: &str,
    component: &'static str,
    dependency: Option<&Dependency>,
    available: &dyn Fn(&str) -> bool,
    not_runnable: &dyn Fn(&str) -> Option<std::path::PathBuf>,
    version: &dyn Fn(&str) -> Option<String>,
) -> Finding {
    let Some(dependency) = dependency else {
        return Finding {
            component,
            level: Level::Ok,
            detail: format!("not declared in [integrations]; `{component}` is not checked"),
        };
    };
    let bin = dependency
        .bin()
        .map(str::to_string)
        .unwrap_or_else(|| greenlift_policy::tooling::default_bin(name).to_string());
    let mode = dependency.mode();
    let missing_name = format!("`{bin}`");
    // Installed, at whichever mode asked for it.
    let present = |mode: DependencyMode| Finding {
        component,
        level: Level::Ok,
        detail: match version(&bin) {
            Some(version) => format!("{} — `{bin}` {version}", mode_word(mode)),
            None => format!(
                "{} — `{bin}` is on PATH but would not answer `--version`",
                mode_word(mode)
            ),
        },
    };
    // Exhaustive over the mode: `off` is not probed at all, and the two
    // remaining modes differ only in what a missing binary means.
    match mode {
        DependencyMode::Off => Finding {
            component,
            level: Level::Ok,
            detail: format!("declared `off` in [integrations]; `{bin}` is not checked"),
        },
        DependencyMode::Required if available(&bin) => present(mode),
        // Found but not a runnable file (a dangling link, a directory): the
        // run's own blocker sentence, so the two never disagree.
        DependencyMode::Required => match not_runnable(&bin) {
            Some(found) => Finding {
                component,
                level: Level::Fail,
                detail: greenlift_policy::tooling::not_runnable_detail(name, &bin, &found),
            },
            None => Finding {
                component,
                level: Level::Fail,
                detail: format!(
                    "required by [integrations] and {missing_name} is not on PATH; every run \
                     is blocked on it: install {missing_name}, or set [integrations] {name} = \
                     \"optional\" in greenlift.toml"
                ),
            },
        },
        DependencyMode::Optional if available(&bin) => present(mode),
        // Reported as a gap, never as a pass.
        DependencyMode::Optional => Finding {
            component,
            level: Level::Warn,
            detail: match not_runnable(&bin) {
                Some(found) => format!(
                    "optional and {missing_name} is found at `{}` but it is not a runnable file; \
                     its checks are a reported gap, not a pass; reinstall {missing_name} to run them",
                    found.display()
                ),
                None => format!(
                    "optional and {missing_name} is not on PATH; its checks are a reported gap, \
                     not a pass"
                ),
            },
        },
    }
}

fn mode_word(mode: DependencyMode) -> &'static str {
    match mode {
        DependencyMode::Required => "required",
        DependencyMode::Optional => "optional",
        DependencyMode::Off => "off",
    }
}

/// Whether THIS repository is trusted, and by which grant (ADR-0007).
///
/// A repository grant covers every policy of the repository. A legacy
/// grant is bound to the pair (declaration, repository), so a key that
/// does not match is not a broken grant — it is a grant for something
/// else, and saying which is the difference between "add a grant" and
/// "you already reviewed this, somewhere else" (P2).
pub(super) fn trust_finding(
    policy: Option<&RepoPolicy>,
    settings: &MachineSettings,
    root: &std::path::Path,
) -> Finding {
    let Some(policy) = policy else {
        return Finding {
            component: "trust",
            level: Level::Warn,
            detail: "no readable greenlift.toml, so this repository has no declaration to grant"
                .into(),
        };
    };
    let identity = greenlift_verify::repo::identity(root);
    let key = greenlift_policy::policy::grant_key(&policy.authority_hash(), &identity);
    match greenlift_policy::policy::trust_status(settings, &identity, &key) {
        greenlift_policy::policy::TrustStatus::Repository => {
            let grant = &settings.trust_repos[&greenlift_policy::policy::repo_key(&identity)];
            Finding {
                component: "trust",
                level: Level::Ok,
                detail: format!(
                    "repository {identity} trusted by {} on {}",
                    grant.reviewed_by, grant.granted_at
                ),
            }
        }
        greenlift_policy::policy::TrustStatus::LegacyExact => {
            let grant = &settings.trust[&key];
            Finding {
                component: "trust",
                level: Level::Ok,
                detail: format!(
                    "granted for {identity} by {} on {} by a legacy grant for this exact \
                     declaration; `greenlift trust grant --reviewed-by <name>` trusts the \
                     repository once instead",
                    grant.reviewed_by, grant.granted_at
                ),
            }
        }
        greenlift_policy::policy::TrustStatus::Missing
        | greenlift_policy::policy::TrustStatus::BypassSession => {
            let others: Vec<String> = settings
                .trust
                .values()
                .chain(settings.trust_repos.values())
                .filter_map(|grant| grant.repo.clone())
                .collect();
            Finding {
                component: "trust",
                level: Level::Warn,
                detail: format!(
                    "{identity} is not trusted; review it with `greenlift trust show`, then run \
                     `greenlift trust grant --reviewed-by <name>` once. {}",
                    if others.is_empty() {
                        format!(
                            "{} grant(s) on this machine are for other repositories or \
                             declarations",
                            settings.trust.len() + settings.trust_repos.len()
                        )
                    } else {
                        format!("the grants on this machine are for: {}", others.join(", "))
                    }
                ),
            }
        }
    }
}

/// The days of runs the legacy-grant count looks back over.
const LEGACY_GRANT_DAYS: i64 = 30;

/// How many runs of the last [`LEGACY_GRANT_DAYS`] days a legacy `[trust]`
/// grant admitted: the evidence for retiring them (a later major, once
/// this says none).
fn legacy_grants_finding(ledger: Option<&Ledger>) -> Finding {
    let Some(ledger) = ledger else {
        return Finding {
            component: "legacy grants",
            level: Level::Ok,
            detail: "no ledger yet, so no run was admitted by a legacy grant".into(),
        };
    };
    let since = (chrono::Utc::now() - chrono::Duration::days(LEGACY_GRANT_DAYS))
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    match ledger.legacy_grant_runs_since(&since) {
        Ok(count) => Finding {
            component: "legacy grants",
            level: Level::Ok,
            detail: format!(
                "{count} run(s) in the last {LEGACY_GRANT_DAYS} days were admitted by a legacy \
                 [trust] grant"
            ),
        },
        Err(e) => Finding {
            component: "legacy grants",
            level: Level::Warn,
            detail: format!("the count of runs admitted by a legacy grant could not be read: {e}"),
        },
    }
}

/// What the ledger says about this repository's grants: the runs a legacy
/// grant admitted and a pending command change, or that the ledger could
/// not be opened to say either.
pub(super) fn grant_history_findings(policy: Option<&RepoPolicy>, repo_dir: &Path) -> Vec<Finding> {
    match paths::ledger_path()
        .ok()
        .filter(|path| path.exists())
        .map(|path| Ledger::open(&path))
        .transpose()
    {
        Ok(ledger) => {
            let mut findings = vec![legacy_grants_finding(ledger.as_ref())];
            findings
                .extend(policy.and_then(|policy| {
                    pending_commands_finding(policy, repo_dir, ledger.as_ref())
                }));
            findings
        }
        Err(e) => vec![ledger_unreadable_finding(&e)],
    }
}

/// A ledger that exists but cannot be opened: neither the legacy-grant
/// count nor a pending command change can be read from it, and saying
/// "none" for either would be a claim the doctor cannot make.
fn ledger_unreadable_finding(error: &dyn std::fmt::Display) -> Finding {
    Finding {
        component: "legacy grants",
        level: Level::Warn,
        detail: format!(
            "the ledger could not be opened ({error}), so neither the runs admitted by a legacy \
             grant nor a pending command change could be read"
        ),
    }
}

/// A change to the repository's commands that no `greenlift run` has said
/// yet, read without consuming it. Nothing when there is none.
fn pending_commands_finding(
    policy: &RepoPolicy,
    root: &std::path::Path,
    ledger: Option<&Ledger>,
) -> Option<Finding> {
    let key = greenlift_policy::policy::repo_key(&greenlift_verify::repo::identity(root));
    let seen = match ledger {
        Some(ledger) => greenlift_routing::trust::observe(
            &greenlift_routing::trust::Reader(ledger),
            &key,
            policy,
        ),
        None => {
            greenlift_routing::trust::observe(&greenlift_routing::trust::NoHistory, &key, policy)
        }
    };
    match seen {
        Ok(Some(change)) => Some(Finding {
            component: "commands",
            level: Level::Warn,
            detail: format!("{} (the next `greenlift run` says it once)", change.text()),
        }),
        Ok(None) => None,
        Err(e) => Some(Finding {
            component: "commands",
            level: Level::Warn,
            detail: format!("the commands this repository last ran under could not be read: {e}"),
        }),
    }
}

/// A lockfile at the root and a profile with no setup step: the
/// profile's commands will run in a bare worktree, where the tree's own
/// dependencies MAY be missing — may, because a documentation profile
/// needs none, and greenlift cannot tell which kind this is. So the line is
/// a warning that names the block to declare, and never a failure, and
/// never something greenlift runs uninvited (SPEC §7). Nothing is said
/// without a lockfile: a Go or Rust repository has nothing to install,
/// and an "ok" line there would claim knowledge greenlift does not have.
/// Shared with `greenlift plan`, so the two say the same thing.
pub fn setup_finding(
    policy: &RepoPolicy,
    lockfiles: &[&greenlift_verify::repo::Ecosystem],
) -> Option<Finding> {
    if lockfiles.is_empty() {
        return None;
    }
    let present = lockfiles
        .iter()
        .map(|ecosystem| ecosystem.lockfile)
        .collect::<Vec<_>>()
        .join(", ");
    let without: Vec<&String> = policy
        .verification
        .profiles
        .iter()
        .filter(|(_, profile)| profile.setup.is_empty())
        .map(|(name, _)| name)
        .collect();
    if without.is_empty() {
        return Some(Finding {
            component: "setup",
            level: Level::Ok,
            detail: format!("{present} present; every profile declares a setup step"),
        });
    }
    let suggested = lockfiles
        .iter()
        .map(|ecosystem| {
            format!(
                "{} → [[verification.profiles.<name>.setup]] argv = [{}]",
                ecosystem.lockfile,
                ecosystem
                    .setup_argv
                    .iter()
                    .map(|arg| format!("{arg:?}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    let names = without
        .iter()
        .map(|name| format!("`{name}`"))
        .collect::<Vec<_>>()
        .join(", ");
    Some(Finding {
        component: "setup",
        level: Level::Warn,
        detail: format!(
            "{present} present, and profile {names} declares no setup step: its commands run \
             in a bare worktree where the tree's dependencies may be unavailable. If they need \
             them, declare the install step (executable authority; changes the policy hash): \
             {suggested}"
        ),
    })
}

/// The `[trials]` envelope as a status line (SPEC §28): off; or on, with
/// whether a seed is set, which candidates are admitted and which are
/// dropped and why, and today's used/max trial count and spend. `enabled`
/// without a seed is a failure: every task is then not eligible, and a
/// machine that believes it is experimenting is not.
pub(super) fn trials_finding(
    settings: &MachineSettings,
    policy: Option<&RepoPolicy>,
    repo_dir: &Path,
) -> Finding {
    if !settings.trials.enabled {
        return Finding {
            component: "trials",
            level: Level::Ok,
            detail: "off".into(),
        };
    }
    let ledger = paths::ledger_path()
        .ok()
        .filter(|path| path.exists())
        .and_then(|path| Ledger::open(&path).ok());
    let identity = greenlift_verify::repo::identity(repo_dir);
    match live_trial::status(repo_dir, policy, settings, &identity, ledger.as_ref()) {
        Ok(status) => trials_status_line(&settings.trials, &status),
        Err(e) => Finding {
            component: "trials",
            level: Level::Warn,
            detail: format!("on, but today's usage could not be read: {e}"),
        },
    }
}

fn trials_status_line(envelope: &TrialEnvelope, status: &live_trial::Status) -> Finding {
    let seed = if status.seed_set {
        "seed set"
    } else {
        "NO SEED, so every task is not eligible; set `seed` in [trials]"
    };
    let admitted = status
        .admission
        .admitted
        .iter()
        .map(|candidate| candidate.path.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let dropped = status
        .admission
        .dropped
        .iter()
        .map(|dropped| format!("{} ({})", dropped.path.display(), dropped.why))
        .collect::<Vec<_>>()
        .join("; ");
    Finding {
        component: "trials",
        level: if status.seed_set {
            Level::Ok
        } else {
            Level::Fail
        },
        detail: format!(
            "on; {seed}; candidates admitted {}{}, dropped {}{}; today {}/{} trials, {}/{} \
             micro-USD",
            status.admission.admitted.len(),
            if admitted.is_empty() {
                String::new()
            } else {
                format!(" [{admitted}]")
            },
            status.admission.dropped.len(),
            if dropped.is_empty() {
                String::new()
            } else {
                format!(" [{dropped}]")
            },
            status.usage.trials,
            envelope.max_daily_trials,
            status.usage.spend_micros,
            envelope.max_trial_cost_micros,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn dependency(mode: &str) -> Dependency {
        toml::from_str::<std::collections::BTreeMap<String, Dependency>>(&format!(
            "d = \"{mode}\"\n"
        ))
        .expect("parses")
        .remove("d")
        .expect("d")
    }

    #[test]
    fn integrations_are_judged_at_the_declared_mode() {
        let missing = |_: &str| false;
        let present = |_: &str| true;
        let no_version = |_: &str| None;
        let not_broken = |_: &str| None;
        let version = |_: &str| Some("1.2.3".to_string());

        let required_missing = integration_finding(
            "greentopo",
            "greentopo",
            Some(&dependency("required")),
            &missing,
            &not_broken,
            &no_version,
        );
        assert_eq!(required_missing.level, Level::Fail);
        assert_eq!(
            required_missing.detail,
            "required by [integrations] and `greentopo` is not on PATH; every run is blocked on \
             it: install `greentopo`, or set [integrations] greentopo = \"optional\" in greenlift.toml"
        );

        let optional_missing = integration_finding(
            "amont",
            "amont",
            Some(&dependency("optional")),
            &missing,
            &not_broken,
            &no_version,
        );
        assert_eq!(optional_missing.level, Level::Warn);
        assert!(
            optional_missing.detail.contains("not a pass"),
            "{}",
            optional_missing.detail
        );

        // `off` is not probed at all, and the line says so rather than
        // failing a repository that declared it does not use the tool.
        let off = integration_finding(
            "greentopo",
            "greentopo",
            Some(&dependency("off")),
            &missing,
            &not_broken,
            &no_version,
        );
        assert_eq!(off.level, Level::Ok);
        assert!(off.detail.contains("not checked"), "{}", off.detail);

        let undeclared = integration_finding(
            "amont_agent",
            "greenbelay",
            None,
            &missing,
            &not_broken,
            &no_version,
        );
        assert_eq!(undeclared.level, Level::Ok);
        assert!(
            undeclared.detail.contains("not declared"),
            "{}",
            undeclared.detail
        );

        let ok = integration_finding(
            "amont_agent",
            "greenbelay",
            Some(&dependency("required")),
            &present,
            &not_broken,
            &version,
        );
        assert_eq!(ok.level, Level::Ok);
        assert!(
            ok.detail.contains("`greenbelay` 1.2.3"),
            "the config key is amont_agent, the binary greenbelay: {}",
            ok.detail
        );
    }

    /// A dangling link where the binary should be is a broken install:
    /// doctor names it as found, with the run blocker's own sentence when
    /// it is required, and as a gap when it is optional.
    #[cfg(unix)]
    #[test]
    fn a_dangling_integration_binary_is_named_as_found() {
        let root = greenlift_core::test_support::temp_dir("doctor-dangling");
        let dir = root.join("bin");
        std::fs::create_dir_all(&dir).unwrap();
        let link = dir.join("greentopo");
        std::os::unix::fs::symlink(root.join("gone"), &link).unwrap();
        let dirs = [dir.clone()];
        let missing = |_: &str| false;
        let no_version = |_: &str| None;
        let not_runnable =
            |bin: &str| greenlift_policy::tooling::not_runnable_in(bin, &dirs, &[String::new()]);

        let required = integration_finding(
            "greentopo",
            "greentopo",
            Some(&dependency("required")),
            &missing,
            &not_runnable,
            &no_version,
        );
        assert_eq!(required.level, Level::Fail);
        assert_eq!(
            required.detail,
            format!(
                "required integration `greentopo` is found at `{}` but it is not a runnable \
                 file; reinstall `greentopo`, or set [integrations] greentopo = \"optional\" in \
                 greenlift.toml",
                link.display()
            )
        );

        let optional = integration_finding(
            "greentopo",
            "greentopo",
            Some(&dependency("optional")),
            &missing,
            &not_runnable,
            &no_version,
        );
        assert_eq!(optional.level, Level::Warn);
        assert_eq!(
            optional.detail,
            format!(
                "optional and `greentopo` is found at `{}` but it is not a runnable file; its \
                 checks are a reported gap, not a pass; reinstall `greentopo` to run them",
                link.display()
            )
        );

        // Nothing of the name there: the absence lines, unchanged.
        let absent = integration_finding(
            "amont",
            "amont",
            Some(&dependency("required")),
            &missing,
            &not_runnable,
            &no_version,
        );
        assert!(
            absent.detail.contains("`amont` is not on PATH"),
            "{}",
            absent.detail
        );
    }

    /// A lockfile with no setup declared warns and names the block; a
    /// declared setup is reported as ok; no lockfile says nothing.
    #[test]
    fn a_lockfile_without_a_declared_setup_is_a_warning_not_a_failure() {
        let toml = "schema_version = 1\n\
                    [[verification.profiles.default.commands]]\n\
                    argv = [\"npm\", \"test\"]\n";
        let policy = RepoPolicy::from_toml_str(toml).expect("policy parses");
        assert!(
            setup_finding(&policy, &[]).is_none(),
            "a Cargo or Go repository has nothing to install and gets no line"
        );
        let npm = greenlift_verify::repo::ECOSYSTEMS
            .iter()
            .find(|e| e.lockfile == "package-lock.json")
            .expect("npm is an ecosystem");
        let finding = setup_finding(&policy, &[npm]).expect("a line");
        assert_eq!(finding.component, "setup");
        assert_eq!(
            finding.level,
            Level::Warn,
            "never a failure: a docs profile may need nothing"
        );
        assert!(
            finding.detail.contains("package-lock.json present"),
            "{}",
            finding.detail
        );
        assert!(finding.detail.contains("`default`"), "{}", finding.detail);
        assert!(
            finding.detail.contains("may be unavailable"),
            "{}",
            finding.detail
        );
        assert!(
            finding.detail.contains("argv = [\"npm\", \"ci\"]"),
            "{}",
            finding.detail
        );
        assert!(
            !finding.detail.contains('\n'),
            "one line: {}",
            finding.detail
        );

        let declared = RepoPolicy::from_toml_str(&format!(
            "schema_version = 1\n\
             [[verification.profiles.default.setup]]\n\
             argv = [\"npm\", \"ci\"]\n{}",
            toml.trim_start_matches("schema_version = 1\n")
        ))
        .expect("policy parses");
        let finding = setup_finding(&declared, &[npm]).expect("a line");
        assert_eq!(finding.level, Level::Ok, "{}", finding.detail);
    }

    fn status(seed_set: bool, dropped: &[(&str, &str)]) -> live_trial::Status {
        live_trial::Status {
            seed_set,
            admission: live_trial::Admission {
                admitted: Vec::new(),
                dropped: dropped
                    .iter()
                    .map(|(path, why)| live_trial::Dropped {
                        path: PathBuf::from(path),
                        why: (*why).to_string(),
                    })
                    .collect(),
            },
            usage: greenlift_ledger::TrialUsage {
                trials: 2,
                spend_micros: 30,
            },
        }
    }

    #[test]
    fn the_trial_envelope_reads_off_when_it_is_off() {
        let settings =
            MachineSettings::from_toml_str("schema_version = 1\n").expect("machine parses");
        let finding = trials_finding(&settings, None, Path::new("."));
        assert_eq!(finding.level, Level::Ok);
        assert_eq!(finding.detail, "off");
    }

    #[test]
    fn an_enabled_seeded_envelope_reports_admission_and_todays_usage() {
        let envelope = TrialEnvelope {
            enabled: true,
            seed: Some(1),
            max_daily_trials: 5,
            max_trial_cost_micros: 100,
            ..TrialEnvelope::default()
        };
        let finding = trials_status_line(&envelope, &status(true, &[("c.toml", "inadmissible")]));
        assert_eq!(finding.level, Level::Ok, "{}", finding.detail);
        for expected in [
            "seed set",
            "admitted 0",
            "dropped 1 [c.toml (inadmissible)]",
            "today 2/5 trials, 30/100 micro-USD",
        ] {
            assert!(finding.detail.contains(expected), "{}", finding.detail);
        }
    }

    #[test]
    fn an_enabled_envelope_without_a_seed_is_a_doctor_failure() {
        let envelope = TrialEnvelope {
            enabled: true,
            ..TrialEnvelope::default()
        };
        let finding = trials_status_line(&envelope, &status(false, &[]));
        assert_eq!(finding.level, Level::Fail);
        assert!(finding.detail.contains("NO SEED"), "{}", finding.detail);
    }
}
