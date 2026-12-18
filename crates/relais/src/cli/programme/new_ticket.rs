//! `relais programme new-ticket <slug> --name <name>`: files a ticket under an
//! id the forge holds for it (docs/plans/2026-12-18-ticket-id-allocator.md,
//! Behaviour 1). Stdout carries `<pair>\t<path>` and nothing else; stderr ends
//! with `new-ticket slug=<slug> tries=<n> outcome=<ok|refused|unreachable>`.
//!
//! Exit codes: 0 filed; 1 the forge refused the reservation; 2 usage; 8 the
//! map is proposed, abandoned or done; 23 the forge cannot be reached and
//! nothing was written.

use std::path::{Path, PathBuf};

use greenlift_core::git::git_command;
use greenlift_programme::programme::ids::{self, Failure, Request};
use greenlift_programme::programme::model::MapStatus;
use greenlift_programme::programme::parse::parse_map;

use super::{print_stdout, CliError, CliOutcome};

/// What `new-ticket` was asked for.
pub(crate) struct NewTicketArgs<'a> {
    pub(crate) slug: &'a str,
    pub(crate) name: &'a str,
    pub(crate) kind: &'a str,
    pub(crate) mode: &'a str,
    pub(crate) due: Option<&'a str>,
    pub(crate) blocked_by: &'a [String],
    pub(crate) dir: Option<&'a Path>,
    pub(crate) remote: Option<&'a str>,
}

fn usage(detail: impl Into<String>) -> CliError {
    CliError::Usage {
        detail: detail.into(),
    }
}

/// `Some(remote)` from the flag, else `RELAIS_REMOTE`, else `origin`.
fn remote_name(flag: Option<&str>, environment: Option<String>) -> String {
    flag.map(str::to_string)
        .or_else(|| environment.filter(|text| !text.trim().is_empty()))
        .unwrap_or_else(|| "origin".to_string())
}

/// The file-name part of a ticket's name: lowercase letters and digits,
/// joined by single dashes, at most 48 characters.
pub(crate) fn name_slug(name: &str) -> String {
    let mut slug = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    let cut: String = slug.chars().take(48).collect();
    cut.trim_end_matches('-').to_string()
}

fn toml_list(items: &[String]) -> String {
    let quoted: Vec<String> = items
        .iter()
        .map(|item| format!("\"{}\"", item.replace('\\', "\\\\").replace('"', "\\\"")))
        .collect();
    format!("[{}]", quoted.join(", "))
}

/// The text of the new ticket file.
pub(crate) fn ticket_text(args: &NewTicketArgs<'_>, repo_name: &str) -> String {
    let due = args
        .due
        .map_or_else(String::new, |date| format!("due = \"{date}\"\n"));
    format!(
        "+++\ntype = \"{}\"\nmode = \"{}\"\nstatus = \"open\"\nblocked_by = {}\nrepos = [\"{}\"]\n{due}+++\n# {}\n\n## Question\n\n",
        args.kind,
        args.mode,
        toml_list(args.blocked_by),
        repo_name,
        args.name.trim(),
    )
}

fn toplevel(base: &Path) -> Result<PathBuf, CliError> {
    let output = git_command(base)
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .map_err(|error| usage(format!("cannot run git in {}: {error}", base.display())))?;
    if !output.status.success() {
        return Err(usage(format!(
            "{} is not inside a git repository",
            base.display()
        )));
    }
    Ok(PathBuf::from(
        String::from_utf8_lossy(&output.stdout).trim(),
    ))
}

fn shell_single_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// The line a person pastes to queue the ticket when the forge is down.
fn inbox_command(slug: &str, name: &str) -> String {
    let note = format!("new-ticket {slug}: {name}");
    format!(
        "printf '%s\\n' {} >> \"${{RELAIS_INBOX:-$HOME/.claude/inbox.md}}\"",
        shell_single_quote(&note)
    )
}

fn summary(slug: &str, tries: u32, outcome: &str) {
    eprintln!("new-ticket slug={slug} tries={tries} outcome={outcome}");
}

pub(crate) fn new_ticket_command(args: &NewTicketArgs<'_>) -> Result<CliOutcome, CliError> {
    if !matches!(args.kind, "research" | "prototype" | "grilling" | "task") {
        return Err(usage(format!(
            "unknown --type `{}`: use one of research, prototype, grilling, task",
            args.kind
        )));
    }
    if !matches!(args.mode, "afk" | "hitl") {
        return Err(usage(format!(
            "unknown --mode `{}`: use one of afk, hitl",
            args.mode
        )));
    }
    let name_slug = name_slug(args.name);
    if name_slug.is_empty() {
        return Err(usage("--name needs at least one letter or digit"));
    }
    let base = match args.dir {
        Some(dir) => dir.to_path_buf(),
        None => std::env::current_dir().map_err(CliError::Cwd)?,
    };
    let repo = toplevel(&base)?;
    let programme_dir = repo.join("docs").join("programmes").join(args.slug);
    let map_path = programme_dir.join("map.md");
    let map_text = std::fs::read_to_string(&map_path).map_err(|cause| CliError::Read {
        what: "the programme map",
        path: map_path.clone(),
        cause,
    })?;
    let (map, _) = parse_map(&map_text);
    match map.status() {
        Some(status @ (MapStatus::Proposed | MapStatus::Abandoned | MapStatus::Done)) => {
            eprintln!(
                "{} is {}: file new work in the follow-ups map",
                args.slug,
                status.as_str()
            );
            return Ok(CliOutcome::NeedsDecision);
        }
        Some(MapStatus::Approved | MapStatus::Standing) | None => {}
    }
    let remote = remote_name(args.remote, std::env::var("RELAIS_REMOTE").ok());
    let session = relais::coordinator::resolve_session().id;
    let date = chrono::Local::now().format("%Y-%m-%d").to_string();
    let seed = std::env::var(ids::SEED_VARIABLE).ok();
    let reserved = ids::reserve(
        &Request {
            repo: &repo,
            remote: &remote,
            slug: args.slug,
            name_slug: &name_slug,
            name: args.name.trim(),
            session: &session,
            date: &date,
        },
        &mut ids::generator(seed.as_deref()),
        &mut ids::generator(None),
    );
    let reserved = match reserved {
        Ok(reserved) => reserved,
        Err(Failure::Refused { tries, reason }) => {
            eprintln!("relais: the forge refused the id reservation: {reason}");
            summary(args.slug, tries, "refused");
            return Ok(CliOutcome::OperationalFailure);
        }
        Err(Failure::Exhausted { tries }) => {
            eprintln!("relais: every one of {tries} drawn ids was already taken");
            summary(args.slug, tries, "refused");
            return Ok(CliOutcome::OperationalFailure);
        }
        Err(Failure::Local { cause }) => {
            return Err(CliError::Operational {
                operation: "programme new-ticket",
                cause: cause.into(),
            });
        }
        Err(Failure::Unreachable { tries, cause }) => {
            eprintln!("relais: cannot reach {remote}: {cause}");
            eprintln!(
                "no id was reserved and nothing was written; to file it later, paste:\n{}",
                inbox_command(args.slug, args.name.trim())
            );
            summary(args.slug, tries, "unreachable");
            return Ok(CliOutcome::ForgeUnreachable);
        }
    };
    let stem = format!("{}-{name_slug}", reserved.pair);
    let path = programme_dir.join(format!("{stem}.md"));
    let repo_name = repo
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    greenlift_core::fsutil::write_atomic(&path, &ticket_text(args, &repo_name)).map_err(
        |cause| CliError::Operational {
            operation: "programme new-ticket (the id is reserved; write the file by hand)",
            cause: Box::new(cause),
        },
    )?;
    summary(args.slug, reserved.tries, "ok");
    print_stdout(&format!("{}\t{}\n", reserved.pair, path.display()))?;
    Ok(CliOutcome::Accepted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_becomes_a_lowercase_dashed_file_name() {
        assert_eq!(name_slug("  Fix the `bump` queue!! "), "fix-the-bump-queue");
        assert_eq!(name_slug("???"), "");
    }

    #[test]
    fn the_remote_is_the_flag_then_the_environment_then_origin() {
        assert_eq!(remote_name(Some("up"), Some("env".into())), "up");
        assert_eq!(remote_name(None, Some("env".into())), "env");
        assert_eq!(remote_name(None, None), "origin");
    }

    #[test]
    fn the_inbox_command_quotes_the_name() {
        assert!(inbox_command("follow-ups", "it's").contains("'new-ticket follow-ups: it'\\''s'"));
    }
}
