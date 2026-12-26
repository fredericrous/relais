//! `greenlift install --git`: the programme-map merge driver in this clone's
//! git config, and its line in the work tree's `.gitattributes`. Preview
//! first; `--write` applies. The calculations live in
//! [`greenlift_programme::programme::merge_driver`].

use crate::cli::ctx::out_line;
use crate::cli::outcome::{CliError, CliOutcome};
use greenlift::install::Mode;
use greenlift_programme::programme::merge_driver as driver;
use std::path::{Path, PathBuf};

fn usage(detail: &str) -> CliError {
    CliError::Usage {
        detail: detail.to_string(),
    }
}

fn failure(
    operation: &'static str,
    cause: impl std::error::Error + Send + Sync + 'static,
) -> CliError {
    CliError::Operational {
        operation,
        cause: Box::new(cause),
    }
}

/// The `git config` commands that set the keys for the binary at `greenlift`.
pub(crate) fn config_commands(greenlift: &Path) -> Vec<String> {
    driver::config_keys(greenlift)
        .iter()
        .map(|(key, value)| format!("git config {key} {}", driver::shell_quote(value)))
        .collect()
}

/// `greenlift install --git [--write]` for the repository the current
/// directory is in.
pub(crate) fn install_git_command(mode: Mode) -> Result<CliOutcome, CliError> {
    let cwd = std::env::current_dir().map_err(CliError::Cwd)?;
    let root = driver::work_tree_root(&cwd)
        .ok_or_else(|| usage("install --git: not inside a git repository"))?;
    let greenlift: PathBuf =
        std::env::current_exe().map_err(|error| failure("install --git", error))?;
    match mode {
        Mode::Preview => {
            out_line!("greenlift install --git (preview)");
            for command in config_commands(&greenlift) {
                out_line!("{command}");
            }
            match driver::attribute_in(&root) {
                driver::Attribute::Absent => {
                    out_line!(".gitattributes: add {}", driver::ATTRIBUTES_LINE);
                }
                driver::Attribute::Driver => {
                    out_line!(".gitattributes: already has {}", driver::ATTRIBUTES_LINE);
                }
                driver::Attribute::OptOut(value) => {
                    out_line!(
                        ".gitattributes: the maps have {value}, an explicit choice; left as it is"
                    );
                }
            }
            out_line!("re-run with --write to apply");
            Ok(CliOutcome::Accepted)
        }
        Mode::Apply => {
            let written = driver::write_keys(&root, &driver::config_keys(&greenlift))
                .map_err(|error| failure("install --git", error))?;
            match written {
                driver::KeysWritten::Unchanged => {
                    out_line!("greenlift install --git: git config is already current");
                }
                driver::KeysWritten::Changed(keys) => {
                    out_line!("greenlift install --git: wrote {}", keys.join(", "));
                }
            }
            let added = driver::add_attribute_line(&root)
                .map_err(|error| failure("install --git", error))?;
            if added {
                out_line!("greenlift install --git: added the line to .gitattributes");
            } else {
                out_line!("greenlift install --git: .gitattributes is already current");
            }
            Ok(CliOutcome::Accepted)
        }
    }
}
