//! `greenlift programme file-inbox`: files each line of the repository's inbox
//! as a ticket (docs/plans/2026-12-24-file-inbox.md). The inbox is claimed by
//! a rename under a lock, each ticket is committed in a worktree from the
//! default branch, and a line leaves the claimed file only after its commit
//! exists; one branch and one pull request carry the run.
//!
//! Stdout is one `<pair>\t<repo-relative path>` line per filed ticket, or one
//! JSON object per line and a last `{"pr": …}` under `--json`.
//!
//! Exit codes: 0 every line filed or already filed; 1 a push, pull request or
//! local failure; 3 another run holds the lock; 23 the forge cannot be reached
//! and nothing was filed; 25 the inbox is partly filed; 130 or 143 a signal.

use std::collections::{BTreeSet, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use greenlift_core::procs::interrupt::{self, Interrupt};
use greenlift_core::procs::LockFile;
use greenlift_programme::programme::ids::{self, Failure};
use serde_json::{json, Value};

use self::line::{asked, is_ours_or_orphan, question_of, Asked, Proof, SlugHint, FOOTER};
use self::port::{
    GitInboxPort, Held, InboxPort, MapState, PortError, Publication, Published, SESSION_PREFIX,
};
use super::inbox::{self, parse_line, InboxLine};
use super::signals::defer_signals;
use super::ticket::{remote_name, repository_name, rev_parse_path, ticket_text, Ticket};
use super::{print_stdout, CliError, CliOutcome, Format};

mod line;
mod port;
#[cfg(test)]
mod tests;

const OPERATION: &str = "programme file-inbox";

/// Whose lines a run files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Claimants {
    /// This session's and the orphans.
    OursAndOrphans,
    Everyone,
}

impl Claimants {
    pub(crate) fn from_all_flag(all: bool) -> Self {
        if all {
            Self::Everyone
        } else {
            Self::OursAndOrphans
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RunMode {
    File,
    DryRun,
}

impl RunMode {
    pub(crate) fn from_dry_run_flag(dry_run: bool) -> Self {
        if dry_run {
            Self::DryRun
        } else {
            Self::File
        }
    }
}

/// What `file-inbox` was asked for.
pub(crate) struct FileInboxArgs<'a> {
    pub(crate) dir: Option<&'a Path>,
    pub(crate) slug: &'a str,
    pub(crate) remote: Option<&'a str>,
    pub(crate) claimants: Claimants,
    pub(crate) mode: RunMode,
    pub(crate) format: Format,
}

/// The facts one run works from.
struct Settings {
    common_dir: PathBuf,
    repository: String,
    remote: String,
    session8: String,
    today: NaiveDate,
    default_slug: String,
    claimants: Claimants,
    format: Format,
    /// The command that resumes or reruns this run.
    rerun: String,
}

/// Where a run writes: `data` to stdout, `say` to stderr.
trait Talk {
    fn data(&mut self, text: &str) -> Result<(), CliError>;
    fn say(&mut self, text: &str);
}

struct Terminal;

impl Talk for Terminal {
    fn data(&mut self, text: &str) -> Result<(), CliError> {
        print_stdout(&format!("{text}\n"))
    }

    fn say(&mut self, text: &str) {
        let _ = writeln!(std::io::stderr(), "{text}"); // stderr closed: nobody to tell
    }
}

/// Why a line stays in the inbox.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Reason {
    OtherSession,
    Unreadable,
    Unreachable,
    Refused(String),
    NoOpenMap { slug: String, from: SlugFrom },
}

/// Where a line's programme came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SlugFrom {
    Line,
    /// `--slug`, or its default: naming another changes the target.
    Flag,
}

impl Reason {
    /// Whether the forge did not take a reservation: no further one is
    /// tried in this run, and a rerun may.
    fn is_forge(&self) -> bool {
        match self {
            Self::Unreachable | Self::Refused(_) => true,
            Self::OtherSession | Self::Unreadable | Self::NoOpenMap { .. } => false,
        }
    }
}

impl std::fmt::Display for Reason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::OtherSession => f.write_str("another session's line (--all files it)"),
            Self::Unreadable => f.write_str("unreadable (expected <date> <session8> <text>)"),
            Self::Unreachable => f.write_str("forge unreachable"),
            Self::Refused(reason) => write!(f, "forge refused: {reason}"),
            Self::NoOpenMap {
                slug,
                from: SlugFrom::Flag,
            } => write!(f, "no open map {slug} (--slug names another)"),
            Self::NoOpenMap {
                slug,
                from: SlugFrom::Line,
            } => write!(f, "no open map {slug} (name an open one in the line)"),
        }
    }
}

/// How a line that names a ticket gets it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    /// A committed ticket already holds it.
    Already {
        stem: String,
    },
    /// This verb's own uncommitted reservation.
    Reuse {
        pair: String,
    },
    Reserve,
}

/// A line that reads, with the programme and name it asks for.
struct Wanted {
    line: InboxLine,
    slug: String,
    slug_from: SlugFrom,
    asked: Asked,
}

/// What a line came to.
enum Outcome {
    Filed {
        wanted: Wanted,
        pair: String,
    },
    Already {
        wanted: Wanted,
        stem: String,
    },
    Duplicate(Wanted),
    /// `wanted` is `None` for a line that asks for no ticket of this run's.
    Kept {
        wanted: Option<Wanted>,
        reason: Reason,
    },
    WouldFile {
        wanted: Wanted,
        pair: Option<String>,
    },
}

fn port_failure(error: PortError) -> CliError {
    CliError::Operational {
        operation: OPERATION,
        cause: Box::new(error),
    }
}

fn file_failure(path: &Path, error: &std::io::Error) -> CliError {
    port_failure(PortError(format!("{}: {error}", path.display())))
}

/// The text of `path`; `None` when there is no such file.
fn read_optional(path: &Path) -> Result<Option<String>, CliError> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(file_failure(path, &error)),
    }
}

fn lines_of(text: &str) -> Vec<String> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_string)
        .collect()
}

/// `text` without the first line equal to `line`.
fn without_line(text: &str, line: &str) -> String {
    let mut removed = false;
    text.split_inclusive('\n')
        .filter(|found| {
            let is_it = !removed && found.trim_end_matches(['\n', '\r']) == line;
            removed |= is_it;
            !is_it
        })
        .collect()
}

/// Removes one line from the claimed file as it is now, never from a copy.
// holds-until: appenders of the inbox stay short one-line `>>` writes, and
// only one opened before the claim's rename reaches the claimed file. A
// write landing between this read and the rename is lost; a writer that
// appends to the claimed file on purpose ends the acceptance, and then
// appenders and this verb must share a lock.
fn drop_line(claimed: &Path, line: &str) -> Result<(), CliError> {
    let Some(text) = read_optional(claimed)? else {
        return Ok(());
    };
    greenlift_core::fsutil::write_atomic(claimed, &without_line(&text, line))
        .map_err(|error| file_failure(claimed, &error))
}

/// Appends what the claimed file still holds to the inbox, then removes it.
fn give_back(claimed: &Path, inbox_file: &Path) -> Result<(), CliError> {
    let kept = lines_of(&read_optional(claimed)?.unwrap_or_default());
    let present = read_optional(inbox_file)?.unwrap_or_default();
    let mut seen: BTreeSet<&str> = present.lines().collect();
    let mut added = String::new();
    for line in &kept {
        if seen.insert(line) {
            added.push_str(line);
            added.push('\n');
        }
    }
    if !added.is_empty() {
        if !present.is_empty() && !present.ends_with('\n') {
            added.insert(0, '\n');
        }
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(inbox_file)
            .and_then(|mut file| {
                file.write_all(added.as_bytes())?;
                file.sync_all()
            })
            .map_err(|error| file_failure(inbox_file, &error))?;
    }
    std::fs::remove_file(claimed).map_err(|error| file_failure(claimed, &error))
}

/// The programmes the lines may file into, to fetch before reading them.
fn slugs_of(lines: &[String], default_slug: &str) -> BTreeSet<String> {
    lines
        .iter()
        .filter_map(|raw| asked(&parse_line(raw)?.text))
        .filter_map(|asked| asked.hint.slug().map(str::to_string))
        .chain([default_slug.to_string()])
        .collect()
}

/// `Err` in the inner result is why the line cannot be filed at all.
fn wanted<P: InboxPort>(
    port: &P,
    settings: &Settings,
    raw: &str,
) -> Result<Result<Wanted, Reason>, CliError> {
    let Some(line) = parse_line(raw) else {
        return Ok(Err(Reason::Unreadable));
    };
    let ours = is_ours_or_orphan(&line, &settings.session8, settings.today);
    if settings.claimants == Claimants::OursAndOrphans && !ours {
        return Ok(Err(Reason::OtherSession));
    }
    let Some(asked) = asked(&line.text) else {
        return Ok(Err(Reason::Unreadable));
    };
    let (slug, slug_from) = match &asked.hint {
        SlugHint::Named(slug) => (slug.clone(), SlugFrom::Line),
        SlugHint::FileIn(slug)
            if port.map_state(slug).map_err(port_failure)? != MapState::Missing =>
        {
            (slug.clone(), SlugFrom::Line)
        }
        SlugHint::FileIn(_) | SlugHint::Unnamed => (settings.default_slug.clone(), SlugFrom::Flag),
    };
    Ok(Ok(Wanted {
        line,
        slug,
        slug_from,
        asked,
    }))
}

/// The dedupe key: a committed ticket that holds the line, else this verb's
/// own open reservation of the name, else a new reservation.
fn step(held: &[Held], wanted: &Wanted) -> Step {
    let holds = |body: &str| match wanted.asked.proof {
        Proof::Text => question_of(body).as_deref() == Some(wanted.line.text.as_str()),
        Proof::Heading => {
            let heading = format!("# {}", wanted.asked.name);
            body.lines().any(|line| line.trim_end() == heading)
        }
    };
    let committed = held.iter().find_map(|found| match found {
        Held::Ticket { stem, body } if holds(body) => Some(stem.clone()),
        Held::Ticket { .. } | Held::Reservation { .. } => None,
    });
    if let Some(stem) = committed {
        return Step::Already { stem };
    }
    held.iter()
        .find_map(|found| match found {
            Held::Reservation {
                pair,
                name,
                session,
            } if session.starts_with(SESSION_PREFIX) && *name == wanted.asked.name => {
                Some(Step::Reuse { pair: pair.clone() })
            }
            Held::Ticket { .. } | Held::Reservation { .. } => None,
        })
        .unwrap_or(Step::Reserve)
}

/// The dedupe step of `wanted`, or why its map takes no ticket. A line that
/// is already filed stays filed after its map closes.
fn next_step<P: InboxPort>(port: &P, wanted: &Wanted) -> Result<Result<Step, Reason>, CliError> {
    let held = port
        .held(&wanted.slug, &wanted.asked.name_slug)
        .map_err(port_failure)?;
    let step = step(&held, wanted);
    if matches!(step, Step::Already { .. }) {
        return Ok(Ok(step));
    }
    Ok(match port.map_state(&wanted.slug).map_err(port_failure)? {
        MapState::Open => Ok(step),
        MapState::Closed | MapState::Missing => Err(Reason::NoOpenMap {
            slug: wanted.slug.clone(),
            from: wanted.slug_from,
        }),
    })
}

fn body_of(wanted: &Wanted, repository: &str) -> String {
    let due = wanted.line.due.map(|date| date.to_string());
    let ticket = Ticket {
        name: &wanted.asked.name,
        kind: "task",
        mode: "afk",
        due: due.as_deref(),
        blocked_by: &[],
    };
    format!(
        "{}{}\n\n{FOOTER}{} by session {}.\n",
        ticket_text(&ticket, repository),
        wanted.line.text,
        wanted.line.date,
        wanted.line.session,
    )
}

fn escaped(line: &str) -> String {
    line.chars()
        .map(|ch| {
            if ch.is_control() {
                ch.escape_default().to_string()
            } else {
                ch.to_string()
            }
        })
        .collect()
}

/// The counts a run ends with.
#[derive(Debug, Clone, Copy, Default)]
struct Tally {
    filed: usize,
    already: usize,
    would_file: usize,
    kept: usize,
    unreachable: usize,
    /// Lines the forge did not take, unreachable or refusing.
    forge_kept: usize,
}

impl Tally {
    fn counting(mut self, outcome: &Outcome) -> Self {
        match outcome {
            Outcome::Filed { .. } => self.filed += 1,
            Outcome::Already { .. } | Outcome::Duplicate(_) => self.already += 1,
            Outcome::WouldFile { .. } => self.would_file += 1,
            Outcome::Kept { reason, .. } => {
                self.kept += 1;
                self.unreachable += usize::from(*reason == Reason::Unreachable);
                self.forge_kept += usize::from(reason.is_forge());
            }
        }
        self
    }

    fn outcome(&self) -> CliOutcome {
        if self.kept == 0 {
            CliOutcome::Accepted
        } else if self.filed == 0 && self.already == 0 && self.unreachable == self.kept {
            CliOutcome::ForgeUnreachable
        } else {
            CliOutcome::PartlyFiled
        }
    }
}

/// Prints one line's outcome.
fn report(
    talk: &mut impl Talk,
    format: Format,
    raw: &str,
    outcome: &Outcome,
) -> Result<(), CliError> {
    let (word, wanted) = match outcome {
        Outcome::Filed { wanted, .. } => ("filed", Some(wanted)),
        Outcome::Already { wanted, .. } => ("already_filed", Some(wanted)),
        Outcome::Duplicate(wanted) => ("duplicate", Some(wanted)),
        Outcome::Kept { wanted, .. } => ("kept", wanted.as_ref()),
        Outcome::WouldFile { wanted, .. } => ("would_file", Some(wanted)),
    };
    let slug = wanted.map(|wanted| wanted.slug.as_str());
    let name = wanted.map(|wanted| wanted.asked.name.as_str());
    let path_of =
        |wanted: &Wanted, stem: &str| format!("docs/programmes/{}/{stem}.md", wanted.slug);
    let path_for = |wanted: &Wanted, pair: &str| {
        path_of(wanted, &format!("{pair}-{}", wanted.asked.name_slug))
    };
    let (pair, path, reason) = match outcome {
        Outcome::Filed { wanted, pair } => {
            (Some(pair.as_str()), Some(path_for(wanted, pair)), None)
        }
        Outcome::Already { wanted, stem } => {
            talk.say(&format!("already filed: {stem}: {}", escaped(raw)));
            (None, Some(path_of(wanted, stem)), None)
        }
        Outcome::Duplicate(_) => {
            talk.say(&format!("duplicate: {}", escaped(raw)));
            (None, None, None)
        }
        Outcome::Kept { reason, .. } => {
            talk.say(&format!("kept: {reason}: {}", escaped(raw)));
            (None, None, Some(reason.to_string()))
        }
        Outcome::WouldFile { wanted, pair } => (
            pair.as_deref(),
            pair.as_deref().map(|pair| path_for(wanted, pair)),
            None,
        ),
    };
    match format {
        Format::Json => {
            let object = json!({
                "line": raw,
                "outcome": word,
                "slug": slug,
                "name": name,
                "pair": pair,
                "path": path,
                "reason": reason,
            });
            talk.data(&object.to_string())
        }
        Format::Text => match outcome {
            Outcome::Filed { .. } => talk.data(&format!(
                "{}\t{}",
                pair.unwrap_or_default(),
                path.unwrap_or_default()
            )),
            Outcome::WouldFile { .. } => talk.data(&format!(
                "would_file\t{}\t{}",
                slug.unwrap_or_default(),
                name.unwrap_or_default()
            )),
            Outcome::Already { .. } | Outcome::Duplicate(_) | Outcome::Kept { .. } => Ok(()),
        },
    }
}

/// The closing lines of a run that reached its end.
fn conclude(
    talk: &mut impl Talk,
    format: Format,
    tally: &Tally,
    url: Option<&str>,
) -> Result<(), CliError> {
    let would_file = match tally.would_file {
        0 => String::new(),
        count => format!(" would_file={count}"),
    };
    talk.say(&format!(
        "file-inbox filed={} already={} kept={}{would_file}",
        tally.filed, tally.already, tally.kept
    ));
    match format {
        Format::Json => {
            talk.data(&json!({ "pr": url.map_or(Value::Null, Value::from) }).to_string())
        }
        Format::Text => Ok(()),
    }
}

/// What a dry run would do with the file a real run would read. Changes and
/// fetches nothing.
fn preview<P: InboxPort>(
    port: &P,
    settings: &Settings,
    talk: &mut impl Talk,
) -> Result<CliOutcome, CliError> {
    let claimed = inbox::claimed_path(&settings.common_dir);
    let text = match read_optional(&claimed)? {
        Some(text) => {
            talk.say(&format!("reading {}", claimed.display()));
            text
        }
        None => read_optional(&inbox::inbox_path(&settings.common_dir))?.unwrap_or_default(),
    };
    talk.say("dry-run: not fetched; refs may be stale");
    let mut tally = Tally::default();
    let mut seen = BTreeSet::new();
    for raw in lines_of(&text) {
        let outcome = match wanted(port, settings, &raw)? {
            Err(reason) => Outcome::Kept {
                wanted: None,
                reason,
            },
            Ok(wanted) if !seen.insert((wanted.slug.clone(), wanted.line.text.clone())) => {
                Outcome::Duplicate(wanted)
            }
            Ok(wanted) => match next_step(port, &wanted)? {
                Ok(Step::Already { stem }) => Outcome::Already { wanted, stem },
                Ok(Step::Reuse { pair }) => Outcome::WouldFile {
                    wanted,
                    pair: Some(pair),
                },
                Ok(Step::Reserve) => Outcome::WouldFile { wanted, pair: None },
                Err(reason) => Outcome::Kept {
                    wanted: Some(wanted),
                    reason,
                },
            },
        };
        tally = tally.counting(&outcome);
        report(talk, settings.format, &raw, &outcome)?;
    }
    conclude(talk, settings.format, &tally, None)?;
    Ok(CliOutcome::Accepted)
}

fn interrupted(signal: Interrupt, settings: &Settings, talk: &mut impl Talk) -> CliOutcome {
    let unfiled = [
        inbox::claimed_path(&settings.common_dir),
        inbox::inbox_path(&settings.common_dir),
    ]
    .into_iter()
    // A file that cannot be read may hold lines, so it is named too.
    .find(|path| {
        read_optional(path).map_or(true, |text| {
            !lines_of(text.as_deref().unwrap_or_default()).is_empty()
        })
    });
    talk.say(&match unfiled {
        Some(path) => format!(
            "greenlift: interrupted; unfiled lines are in {}",
            path.display()
        ),
        None => "greenlift: interrupted; no line is left unfiled".to_string(),
    });
    talk.say(&format!("resume: {}", settings.rerun));
    match signal {
        Interrupt::Int => CliOutcome::Sigint,
        Interrupt::Term => CliOutcome::Sigterm,
    }
}

fn commit<P: InboxPort>(
    port: &mut P,
    settings: &Settings,
    wanted: Wanted,
    pair: String,
) -> Result<Outcome, CliError> {
    let stem = format!("{pair}-{}", wanted.asked.name_slug);
    port.commit_ticket(&wanted.slug, &stem, &body_of(&wanted, &settings.repository))
        .map_err(|error| port_failure(PortError(format!("{error}\nrerun:\n{}", settings.rerun))))?;
    Ok(Outcome::Filed { wanted, pair })
}

/// Files one wanted line: reserves unless it need not, and commits.
/// `stopped` is why this run reserves no more, once the forge said so.
fn file_one<P: InboxPort>(
    port: &mut P,
    settings: &Settings,
    wanted: Wanted,
    stopped: Option<&Reason>,
    position: (usize, usize),
    talk: &mut impl Talk,
) -> Result<Outcome, CliError> {
    let kept = |wanted, reason| {
        Ok(Outcome::Kept {
            wanted: Some(wanted),
            reason,
        })
    };
    let pair = match next_step(port, &wanted)? {
        Err(reason) => return kept(wanted, reason),
        Ok(Step::Already { stem }) => return Ok(Outcome::Already { wanted, stem }),
        Ok(Step::Reuse { pair }) => pair,
        Ok(Step::Reserve) => {
            if let Some(reason) = stopped {
                return kept(wanted, reason.clone());
            }
            talk.say(&format!("filing {}/{}", position.0, position.1));
            let asked = &wanted.asked;
            let reason = match port.reserve(&wanted.slug, &asked.name_slug, &asked.name) {
                Ok(reserved) => return commit(port, settings, wanted, reserved.pair),
                Err(Failure::Unreachable { .. }) => Reason::Unreachable,
                Err(Failure::Refused { reason, .. }) => Reason::Refused(escaped(&reason)),
                Err(Failure::Exhausted { tries }) => {
                    Reason::Refused(format!("every one of {tries} drawn ids was taken"))
                }
                Err(Failure::Local { cause }) => return Err(port_failure(PortError(cause))),
            };
            return kept(wanted, reason);
        }
    };
    commit(port, settings, wanted, pair)
}

/// How far the claimed lines got.
enum Filing {
    Stopped(Interrupt),
    Finished(Tally),
}

/// Files the claimed lines one at a time.
fn file_lines<P: InboxPort>(
    port: &mut P,
    settings: &Settings,
    talk: &mut impl Talk,
    cancel: &dyn Fn() -> Option<Interrupt>,
) -> Result<Filing, CliError> {
    let claimed = inbox::claimed_path(&settings.common_dir);
    let lines = lines_of(&read_optional(&claimed)?.unwrap_or_default());
    let mut tally = Tally::default();
    // Why each `(programme, text)` was kept; `None` when it was filed.
    let mut seen: HashMap<(String, String), Option<Reason>> = HashMap::new();
    let mut stopped: Option<Reason> = None;
    for (index, raw) in lines.iter().enumerate() {
        if let Some(signal) = cancel() {
            return Ok(Filing::Stopped(signal));
        }
        let outcome = match wanted(port, settings, raw)? {
            Err(reason) => Outcome::Kept {
                wanted: None,
                reason,
            },
            Ok(wanted) => {
                let key = (wanted.slug.clone(), wanted.line.text.clone());
                match seen.get(&key) {
                    Some(None) => Outcome::Duplicate(wanted),
                    Some(Some(reason)) => Outcome::Kept {
                        reason: reason.clone(),
                        wanted: Some(wanted),
                    },
                    None => {
                        let outcome = file_one(
                            port,
                            settings,
                            wanted,
                            stopped.as_ref(),
                            (index + 1, lines.len()),
                            talk,
                        )?;
                        let kept = match &outcome {
                            Outcome::Kept { reason, .. } => Some(reason.clone()),
                            Outcome::Filed { .. }
                            | Outcome::Already { .. }
                            | Outcome::Duplicate(_)
                            | Outcome::WouldFile { .. } => None,
                        };
                        stopped = stopped.or_else(|| kept.clone().filter(Reason::is_forge));
                        seen.insert(key, kept);
                        outcome
                    }
                }
            }
        };
        // The commit exists, so the line goes before anything can fail to
        // print.
        match outcome {
            Outcome::Filed { .. } | Outcome::Already { .. } | Outcome::Duplicate(_) => {
                drop_line(&claimed, raw)?;
            }
            Outcome::Kept { .. } | Outcome::WouldFile { .. } => {}
        }
        tally = tally.counting(&outcome);
        report(talk, settings.format, raw, &outcome)?;
    }
    Ok(cancel().map_or(Filing::Finished(tally), Filing::Stopped))
}

/// Publishes what the inbox worktree holds; the pull request's URL, if any.
fn publish<P: InboxPort>(
    port: &mut P,
    settings: &Settings,
    talk: &mut impl Talk,
) -> Result<Option<String>, PortError> {
    let Some(branch) = port.pending_branch()? else {
        return Ok(None);
    };
    talk.say(&format!("publishing {branch}"));
    let Publication {
        published,
        worktree_left,
    } = port.publish()?;
    if let Some(warning) = worktree_left {
        talk.say(&format!("greenlift: {warning}"));
    }
    Ok(match published {
        Published::PullRequest(url) => {
            talk.say(&format!("pr: {url}"));
            Some(url)
        }
        Published::PushedOnly { branch } => {
            talk.say(&format!(
                "gh does not serve {}: open the pull request for branch {branch} by hand",
                settings.remote
            ));
            None
        }
    })
}

/// A real run: lock, fetch, claim, file, give back, publish.
fn file<P: InboxPort>(
    port: &mut P,
    settings: &Settings,
    talk: &mut impl Talk,
    cancel: &dyn Fn() -> Option<Interrupt>,
) -> Result<CliOutcome, CliError> {
    let directory = inbox::inbox_dir(&settings.common_dir);
    std::fs::create_dir_all(&directory).map_err(|error| file_failure(&directory, &error))?;
    let lock = inbox::lock_path(&settings.common_dir);
    let Some(_held) =
        LockFile::try_acquire_private(&lock).map_err(|error| file_failure(&lock, &error))?
    else {
        talk.say(&format!("another file-inbox holds {}", lock.display()));
        return Ok(CliOutcome::Blocked);
    };
    let claimed = inbox::claimed_path(&settings.common_dir);
    let inbox_file = inbox::inbox_path(&settings.common_dir);
    let left = read_optional(&claimed)?;
    let resumed = left.is_some();
    let waiting = match left {
        Some(text) => Some(text),
        None => read_optional(&inbox_file)?,
    };
    let lines = lines_of(waiting.as_deref().unwrap_or_default());
    let leftover = port.pending_branch().map_err(port_failure)?;
    if !lines.is_empty() || leftover.is_some() {
        if let Err(error) = port.refresh(&slugs_of(&lines, &settings.default_slug)) {
            // Ctrl-C reaches the fetch too: the signal is the outcome then.
            if let Some(signal) = cancel() {
                return Ok(interrupted(signal, settings, talk));
            }
            talk.say(&format!(
                "greenlift: cannot reach {}: {error}\nnothing was changed; rerun:\n{}",
                settings.remote, settings.rerun
            ));
            return Ok(CliOutcome::ForgeUnreachable);
        }
    }
    if resumed {
        talk.say(&format!("resuming {}", claimed.display()));
    } else if waiting.is_some() {
        std::fs::rename(&inbox_file, &claimed)
            .map_err(|error| file_failure(&inbox_file, &error))?;
    }
    let tally = match file_lines(port, settings, talk, cancel)? {
        Filing::Stopped(signal) => return Ok(interrupted(signal, settings, talk)),
        Filing::Finished(tally) => tally,
    };
    let still_waiting = if resumed {
        lines_of(&read_optional(&inbox_file)?.unwrap_or_default()).len()
    } else {
        0
    };
    if claimed.exists() {
        give_back(&claimed, &inbox_file)?;
    }
    let published = publish(port, settings, talk);
    let url = published.as_ref().ok().and_then(|url| url.as_deref());
    // Judged last: a closed stdout must not hide a failed publish.
    let concluded = conclude(talk, settings.format, &tally, url);
    // A signal during the push or `gh` is the outcome, however they ended.
    if let Some(signal) = cancel() {
        if let Err(error) = &published {
            talk.say(&format!(
                "greenlift: the filed tickets are not published: {error}"
            ));
        }
        return Ok(interrupted(signal, settings, talk));
    }
    published
        .map_err(|error| port_failure(PortError(format!("{error}\nrerun:\n{}", settings.rerun))))?;
    concluded?;
    if tally.forge_kept > 0 {
        talk.say(&format!("rerun: {}", settings.rerun));
    }
    if still_waiting > 0 {
        talk.say(&format!(
            "{still_waiting} lines still in inbox.md; run: {}",
            settings.rerun
        ));
        return Ok(CliOutcome::PartlyFiled);
    }
    Ok(tally.outcome())
}

/// The command that repeats this run, with the flags it was given.
fn rerun_command(args: &FileInboxArgs<'_>) -> String {
    let mut command = "greenlift programme file-inbox".to_string();
    if let Some(dir) = args.dir {
        let dir = inbox::shell_single_quote(&dir.display().to_string());
        command.push_str(&format!(" --dir {dir}"));
    }
    if args.slug != "follow-ups" {
        command.push_str(&format!(" --slug {}", inbox::shell_single_quote(args.slug)));
    }
    if let Some(remote) = args.remote {
        command.push_str(&format!(" --remote {}", inbox::shell_single_quote(remote)));
    }
    if args.claimants == Claimants::Everyone {
        command.push_str(" --all");
    }
    if args.format == Format::Json {
        command.push_str(" --json");
    }
    command
}

/// The composition root: the one place the git port is built.
pub(crate) fn file_inbox_command(args: &FileInboxArgs<'_>) -> Result<CliOutcome, CliError> {
    let base = match args.dir {
        Some(dir) => dir.to_path_buf(),
        None => std::env::current_dir().map_err(CliError::Cwd)?,
    };
    let repo = rev_parse_path(&base, "--show-toplevel")?;
    let common_dir = rev_parse_path(&base, "--git-common-dir")?;
    let repository = repository_name(&common_dir);
    let main_checkout = if common_dir.ends_with(".git") {
        common_dir.parent().unwrap_or(&common_dir)
    } else {
        &common_dir
    };
    let worktree = main_checkout
        .parent()
        .unwrap_or(main_checkout)
        .join(format!("{repository}-wt-file-inbox"));
    let now = chrono::Local::now();
    let session8 = inbox::session8(&greenlift::coordinator::resolve_session().id);
    let remote = remote_name(args.remote, std::env::var("GREENLIFT_REMOTE").ok());
    let seed = std::env::var(ids::SEED_VARIABLE).ok();
    let mut pairs = ids::generator(seed.as_deref());
    let mut nonces = ids::generator(None);
    let mut port = GitInboxPort {
        repo,
        common_dir: common_dir.clone(),
        worktree,
        remote: remote.clone(),
        session8: session8.clone(),
        date: now.format("%Y-%m-%d").to_string(),
        today: now.date_naive(),
        cancel: interrupt::flag(),
        allocate: Box::new(move |request| ids::reserve(request, &mut pairs, &mut nonces)),
    };
    let settings = Settings {
        common_dir,
        repository,
        remote,
        session8,
        today: now.date_naive(),
        default_slug: args.slug.to_string(),
        claimants: args.claimants,
        format: args.format,
        rerun: rerun_command(args),
    };
    match args.mode {
        RunMode::DryRun => preview(&port, &settings, &mut Terminal),
        RunMode::File => {
            defer_signals("programme file-inbox: handling signals")?;
            file(&mut port, &settings, &mut Terminal, &interrupt::pending)
        }
    }
}
