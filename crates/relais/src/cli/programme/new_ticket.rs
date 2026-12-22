//! `relais programme new-ticket <slug> --name <name>`: files a ticket under an
//! id the forge holds for it (docs/plans/2026-12-18-ticket-id-allocator.md,
//! Behaviour 1). Stdout carries `<pair>\t<path>` and nothing else; stderr ends
//! with `new-ticket slug=<slug> tries=<n> outcome=<ok|refused|unreachable>`.
//!
//! Exit codes: 0 filed; 1 the forge refused the reservation; 2 usage; 8 the
//! map is proposed, abandoned or done; 23 the forge cannot be reached and
//! nothing was written; 130 or 143 a signal arrived (the reserved ticket file
//! is still written, and stderr names the pair and the path).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use greenlift_core::git::git_command;
use greenlift_core::procs::interrupt;
use greenlift_programme::programme::ids::{self, Failure, Request};
use greenlift_programme::programme::model::MapStatus;
use greenlift_programme::programme::parse::parse_map;

use super::{print_stdout, CliError, CliOutcome};

/// What `new-ticket` was asked for.
#[derive(Clone, Copy)]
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

pub(super) fn usage(detail: impl Into<String>) -> CliError {
    CliError::Usage {
        detail: detail.into(),
    }
}

/// `Some(remote)` from the flag, else `RELAIS_REMOTE`, else `origin`.
pub(super) fn remote_name(flag: Option<&str>, environment: Option<String>) -> String {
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
        .map(|name| format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\"")))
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

/// One path `git rev-parse` prints for `base`, absolute.
pub(super) fn rev_parse_path(base: &Path, flag: &str) -> Result<PathBuf, CliError> {
    let output = git_command(base)
        .args(["rev-parse", "--path-format=absolute", flag])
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

/// The repository's own name, the same from every worktree: the directory
/// holding the common `.git`, or a bare repository's name without `.git`.
pub(crate) fn repository_name(common_dir: &Path) -> String {
    let name_of = |path: &Path| {
        path.file_name()
            .map_or_else(String::new, |file| file.to_string_lossy().into_owned())
    };
    let own = name_of(common_dir);
    if own == ".git" {
        common_dir.parent().map_or_else(String::new, name_of)
    } else {
        own.strip_suffix(".git").unwrap_or(&own).to_string()
    }
}

pub(super) fn shell_single_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// The command a person pastes to queue the ticket in the repository's
/// inbox (`<git-common-dir>/greenharness/inbox.md`, one
/// `<date> <session8> <text>` line) when the forge is down.
pub(crate) fn inbox_command(
    common_dir: &Path,
    date: &str,
    session: &str,
    slug: &str,
    name: &str,
) -> String {
    let inbox = common_dir.join("greenharness").join("inbox.md");
    let session8: String = session.chars().take(8).collect();
    let line = format!("{date} {session8} new-ticket {slug}: {name}");
    format!(
        "mkdir -p {} && printf '%s\\n' {} >> {}",
        shell_single_quote(&common_dir.join("greenharness").display().to_string()),
        shell_single_quote(&line),
        shell_single_quote(&inbox.display().to_string())
    )
}

/// Defers SIGINT and SIGTERM so a reservation, once pushed, is carried to
/// its end instead of being left behind by a dying process.
pub(super) fn defer_signals(operation: &'static str) -> Result<(), CliError> {
    interrupt::defer().map_err(|cause| CliError::Operational {
        operation,
        cause: Box::new(cause),
    })
}

/// The test seam `RELAIS_TEST_INTERRUPT_AFTER_RESERVE` (`INT` or `TERM`):
/// signals this process right after the reservation, and waits until the
/// deferred handler has recorded it.
pub(super) fn raise_test_interrupt() {
    let Ok(signal) = std::env::var("RELAIS_TEST_INTERRUPT_AFTER_RESERVE") else {
        return;
    };
    let sent = Command::new("kill")
        .arg(format!("-{signal}"))
        .arg(std::process::id().to_string())
        .status()
        .is_ok_and(|status| status.success());
    if !sent {
        eprintln!("relais: the test interrupt could not be sent");
        return;
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while interrupt::pending().is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The outcome of a signal that arrived, with its message: what is reserved
/// (`Some((pair, path))`) or that nothing is. `None` when no signal came.
pub(super) fn interrupted(reserved: Option<(&str, &Path)>) -> Option<CliOutcome> {
    let outcome = match interrupt::pending()? {
        interrupt::Interrupt::Int => CliOutcome::Sigint,
        interrupt::Interrupt::Term => CliOutcome::Sigterm,
    };
    match reserved {
        Some((pair, path)) => {
            eprintln!("relais: interrupted; reserved {pair}: {}", path.display());
        }
        None => eprintln!("relais: interrupted; nothing was reserved"),
    }
    Some(outcome)
}

fn summary(verb: &str, slug: &str, tries: u32, outcome: &str) {
    eprintln!("{verb} slug={slug} tries={tries} outcome={outcome}");
}

/// The ticket's name slug, once `--type`, `--mode` and `--name` are valid.
fn checked_name_slug(args: &NewTicketArgs<'_>) -> Result<String, CliError> {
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
    if args.name.chars().any(char::is_control) {
        return Err(usage("--name must not contain a control character"));
    }
    if let Some(due) = args.due {
        let real = due.len() == 10 && chrono::NaiveDate::parse_from_str(due, "%Y-%m-%d").is_ok();
        if !real {
            return Err(usage(format!(
                "--due `{due}` is not a real date: use YYYY-MM-DD"
            )));
        }
    }
    let slug = name_slug(args.name);
    if slug.is_empty() {
        return Err(usage("--name needs at least one letter or digit"));
    }
    Ok(slug)
}

/// `Some(NeedsDecision)` when the map takes no new work.
fn closed_map(slug: &str, name: &str, map_path: &Path) -> Result<Option<CliOutcome>, CliError> {
    let map_text = std::fs::read_to_string(map_path).map_err(|cause| CliError::Read {
        what: "the programme map",
        path: map_path.to_path_buf(),
        cause,
    })?;
    let (map, _) = parse_map(&map_text);
    match map.status() {
        Some(status @ (MapStatus::Proposed | MapStatus::Abandoned | MapStatus::Done)) => {
            let quoted = name
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('$', "\\$")
                .replace('`', "\\`");
            eprintln!(
                "{slug} is {}: file new work in the follow-ups map: relais programme new-ticket follow-ups --name \"{quoted}\"",
                status.as_str()
            );
            Ok(Some(CliOutcome::NeedsDecision))
        }
        Some(MapStatus::Approved | MapStatus::Standing) | None => Ok(None),
    }
}

/// What the person does next after a refusal or an exhausted draw: the inbox
/// command when the verb has one, then `advice` when there is some.
fn print_next_step(remote: &str, inbox: Option<&str>, written: &str, advice: &str) {
    match inbox {
        Some(inbox) => eprintln!("no id was reserved and {written}; to file it later, paste:\n{inbox}"),
        None => eprintln!("no id was reserved and nothing was changed; retry when {remote} accepts the reservation"),
    }
    if !advice.is_empty() {
        eprintln!("{advice}");
    }
}

/// The outcome of a reservation that handed out no pair, for the verb
/// `verb`. `inbox` is the command that queues the work for later, when the
/// verb has one.
pub(super) fn failed(
    failure: Failure,
    verb: &str,
    remote: &str,
    inbox: Option<&str>,
    slug: &str,
) -> Result<CliOutcome, CliError> {
    match failure {
        Failure::Refused { tries, reason } => {
            eprintln!("relais: the forge refused the id reservation: {reason}");
            print_next_step(remote, inbox, "nothing was written", "");
            summary(verb, slug, tries, "refused");
            Ok(CliOutcome::OperationalFailure)
        }
        Failure::Exhausted { tries } => {
            eprintln!("relais: every one of {tries} drawn ids was already taken");
            print_next_step(
                remote,
                inbox,
                "nothing was written",
                "retry; if it repeats, report it",
            );
            summary(verb, slug, tries, "refused");
            Ok(CliOutcome::OperationalFailure)
        }
        Failure::Local { cause } => Err(CliError::Operational {
            operation: "programme new-ticket",
            cause: cause.into(),
        }),
        Failure::Unreachable { tries, cause } => {
            eprintln!("relais: cannot reach {remote}: {cause}");
            match inbox {
                Some(inbox) => eprintln!(
                    "no id was reserved and nothing was written; to file it later, paste:\n{inbox}"
                ),
                None => eprintln!(
                    "no id was reserved and nothing was changed; retry when {remote} is reachable"
                ),
            }
            summary(verb, slug, tries, "unreachable");
            Ok(CliOutcome::ForgeUnreachable)
        }
    }
}

pub(crate) fn new_ticket_command(args: &NewTicketArgs<'_>) -> Result<CliOutcome, CliError> {
    let name_slug = checked_name_slug(args)?;
    let base = match args.dir {
        Some(dir) => dir.to_path_buf(),
        None => std::env::current_dir().map_err(CliError::Cwd)?,
    };
    let repo = rev_parse_path(&base, "--show-toplevel")?;
    let common_dir = rev_parse_path(&base, "--git-common-dir")?;
    let programme_dir = repo.join("docs").join("programmes").join(args.slug);
    if let Some(outcome) = closed_map(args.slug, args.name.trim(), &programme_dir.join("map.md"))? {
        return Ok(outcome);
    }
    let existing = greenlift_programme::programme::load::branch_ticket_ids(&repo, args.slug)
        .map_err(|error| CliError::Operational {
            operation: "programme new-ticket: listing the tickets",
            cause: Box::new(error),
        })?;
    let mut blocked_by = Vec::new();
    for given in args.blocked_by {
        match super::resolve_ticket_id(args.slug, given, existing.iter().map(String::as_str)) {
            Ok(stem) => blocked_by.push(stem),
            Err(outcome) => return Ok(outcome),
        }
    }
    let remote = remote_name(args.remote, std::env::var("RELAIS_REMOTE").ok());
    let session = relais::coordinator::resolve_session().id;
    let date = chrono::Local::now().format("%Y-%m-%d").to_string();
    let seed = std::env::var(ids::SEED_VARIABLE).ok();
    let request = Request {
        repo: &repo,
        remote: &remote,
        slug: args.slug,
        name_slug: &name_slug,
        name: args.name.trim(),
        session: &session,
        date: &date,
    };
    defer_signals("programme new-ticket: handling signals")?;
    if let Some(outcome) = interrupted(None) {
        return Ok(outcome);
    }
    let reserved = match ids::reserve(
        &request,
        &mut ids::generator(seed.as_deref()),
        &mut ids::generator(None),
    ) {
        Ok(reserved) => reserved,
        Err(failure) => {
            if let Some(outcome) = interrupted(None) {
                return Ok(outcome);
            }
            let inbox = inbox_command(&common_dir, &date, &session, args.slug, args.name.trim());
            return failed(failure, "new-ticket", &remote, Some(&inbox), args.slug);
        }
    };
    raise_test_interrupt();
    let path = programme_dir.join(format!("{}-{name_slug}.md", reserved.pair));
    let text = ticket_text(
        &NewTicketArgs {
            blocked_by: &blocked_by,
            ..*args
        },
        &repository_name(&common_dir),
    );
    if let Err(cause) = greenlift_core::fsutil::write_atomic(&path, &text) {
        eprintln!(
            "relais: reserved {}, but could not write {}; write the ticket there by hand",
            reserved.pair,
            path.display()
        );
        return Err(CliError::Operational {
            operation: "programme new-ticket: writing the ticket",
            cause: Box::new(cause),
        });
    }
    if let Some(outcome) = interrupted(Some((&reserved.pair, &path))) {
        return Ok(outcome);
    }
    summary("new-ticket", args.slug, reserved.tries, "ok");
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
    fn the_inbox_command_appends_one_dated_line_to_the_repository_inbox() {
        let command = inbox_command(
            Path::new("/r/relais/.git"),
            "2026-12-18",
            "0123456789abcdef",
            "follow-ups",
            "it's",
        );
        assert!(
            command.contains("'2026-12-18 01234567 new-ticket follow-ups: it'\\''s'"),
            "{command}"
        );
        // `join` writes the platform's separator, so build the path as the code does.
        let inbox = Path::new("/r/relais/.git")
            .join("greenharness")
            .join("inbox.md");
        assert!(
            command.ends_with(&format!(">> '{}'", inbox.display())),
            "{command}"
        );
    }

    #[test]
    fn the_repository_name_is_the_same_from_every_worktree() {
        assert_eq!(repository_name(Path::new("/d/relais/.git")), "relais");
        assert_eq!(repository_name(Path::new("/d/origin.git")), "origin");
    }
}
