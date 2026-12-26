//! Where this invocation reads and writes, and the tools on PATH it
//! needs: the config and state directories, git, and `git merge-tree`.

use super::{Finding, Level};
use greenlift_core::paths;

/// The `git` line and whether `git merge-tree --write-tree` is there, in
/// that order.
pub(super) fn git_findings() -> Vec<Finding> {
    let mut findings = Vec::new();
    check_command("git", &["--version"], &mut findings, "git");
    findings.push(merge_tree_finding(
        greenlift_admission::workspace::merge_tree_supported(),
    ));
    findings
}

/// One PATH lookup for the whole crate, so `doctor` agrees with the
/// backend's own discovery about what is installed — extension suffixes
/// on Windows included (audit C2).
fn binary_on_path(name: &str) -> Option<std::path::PathBuf> {
    greenlift_policy::tooling::which(name)
}

fn check_command(name: &str, args: &[&str], findings: &mut Vec<Finding>, component: &'static str) {
    match binary_on_path(name) {
        None => findings.push(Finding {
            component,
            level: Level::Fail,
            detail: format!("`{name}` is not on PATH"),
        }),
        Some(binary) => {
            let output = std::process::Command::new(&binary).args(args).output();
            match output {
                Ok(output) if output.status.success() => findings.push(Finding {
                    component,
                    level: Level::Ok,
                    detail: format!(
                        "`{}` — {}",
                        binary.to_string_lossy(),
                        String::from_utf8_lossy(&output.stdout).trim()
                    ),
                }),
                Ok(_) => findings.push(Finding {
                    component,
                    level: Level::Fail,
                    detail: format!("`{name}` exists but failed to run"),
                }),
                Err(e) => findings.push(Finding {
                    component,
                    level: Level::Fail,
                    detail: format!("`{name}` could not be launched: {e}"),
                }),
            }
        }
    }
}

/// Where the machine authority and the state actually live for this
/// invocation, and whether the environment moved them. An environment
/// that relocates `machine.toml` relocates the trust grants and the
/// spending ceilings with it, which is worth a `!` even when it is
/// exactly what the caller intended.
pub(super) fn directory_findings() -> Vec<Finding> {
    let mut findings = Vec::new();
    match paths::home_dir() {
        Ok(_) => {}
        Err(e) => findings.push(Finding {
            component: "home",
            level: if paths::dir_override(paths::CONFIG_DIR_ENV).is_some()
                && paths::dir_override(paths::STATE_DIR_ENV).is_some()
            {
                // Both directories are given explicitly: nothing needs a
                // home directory, so this is informational.
                Level::Warn
            } else {
                Level::Fail
            },
            detail: e.to_string(),
        }),
    }
    // The resolver travels with its label, so the line can never name one
    // directory and print the other's path.
    type Resolve = fn() -> Result<std::path::PathBuf, paths::HomeUnset>;
    for (env, label, carries, resolve) in [
        (
            paths::CONFIG_DIR_ENV,
            "config",
            "the machine authority (trust grants, spending ceilings, permissions)",
            paths::config_dir as Resolve,
        ),
        (
            paths::STATE_DIR_ENV,
            "state",
            "the ledger, the artifact registry and every run's artifacts",
            paths::state_dir as Resolve,
        ),
    ] {
        let (level, detail) = match paths::dir_override(env) {
            Some(dir) => (
                Level::Warn,
                format!(
                    "{label} directory is {} — relocated by {env}, so {carries} come from there, \
                     not from the defaults under $HOME",
                    dir.display()
                ),
            ),
            None => (
                Level::Ok,
                match resolve() {
                    Ok(dir) => format!("{label} directory is {}", dir.display()),
                    // Reported once above as the `home` finding; here it
                    // is only the reason this line has no directory.
                    Err(_) => format!("{label} directory cannot be resolved without HOME"),
                },
            ),
        };
        findings.push(Finding {
            component: "directories",
            level,
            detail,
        });
    }
    findings
}

/// Whether `git merge-tree --write-tree` is available: a `kind: verify`
/// run detects conflicts and builds its tree with it. A warning, not a
/// blocker: only a verify run needs it, and it says so when it is refused.
fn merge_tree_finding(support: Result<(), String>) -> Finding {
    match support {
        Ok(()) => Finding {
            component: "git merge-tree",
            level: Level::Ok,
            detail: format!(
                "git {}.{} or newer: `kind: verify` can apply a candidate",
                greenlift_admission::workspace::MERGE_TREE_MIN_GIT.0,
                greenlift_admission::workspace::MERGE_TREE_MIN_GIT.1
            ),
        },
        Err(detail) => Finding {
            component: "git merge-tree",
            level: Level::Warn,
            detail: format!("{detail}; `kind: verify` runs will be refused"),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relocated_directories_are_named_and_flagged() {
        let findings = directory_findings();
        let directories: Vec<&Finding> = findings
            .iter()
            .filter(|finding| finding.component == "directories")
            .collect();
        assert_eq!(directories.len(), 2, "config and state");
        for finding in directories {
            match paths::dir_override(paths::CONFIG_DIR_ENV).is_some()
                || paths::dir_override(paths::STATE_DIR_ENV).is_some()
            {
                // Under `cargo test` neither override is normally set;
                // the release scenarios set both, and then the line must
                // say the environment moved the machine authority.
                true if finding.level == Level::Warn => {
                    assert!(
                        finding.detail.contains("relocated by"),
                        "{}",
                        finding.detail
                    )
                }
                _ => assert!(
                    finding.detail.contains("directory is"),
                    "{}",
                    finding.detail
                ),
            }
        }
    }
}
