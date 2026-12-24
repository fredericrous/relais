//! `relais programme new-ticket <slug> --name <name>`: files a ticket under an
//! id the forge holds for it (docs/plans/2026-12-18-ticket-id-allocator.md,
//! Behaviour 1). Stdout carries `<pair>\t<path>` and nothing else; stderr ends
//! with `new-ticket slug=<slug> tries=<n> outcome=<ok|refused|unreachable>`.
//!
//! Exit codes: 0 filed; 1 the forge refused the reservation; 2 usage; 8 the
//! map is proposed, abandoned or done; 23 the forge cannot be reached and
//! nothing was written; 130 or 143 a signal arrived (the reserved ticket file
//! is still written, and stderr names the pair and the path).

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use greenlift_core::procs::interrupt;
use greenlift_programme::programme::ids::{self, Failure, Request};
use greenlift_programme::programme::model::MapStatus;
use greenlift_programme::programme::parse::parse_map;

use super::inbox::inbox_command;
use super::ticket::{
    name_slug, remote_name, repository_name, rev_parse_path, ticket_text, usage, Ticket,
};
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
        &Ticket {
            name: args.name,
            kind: args.kind,
            mode: args.mode,
            due: args.due,
            blocked_by: &blocked_by,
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
