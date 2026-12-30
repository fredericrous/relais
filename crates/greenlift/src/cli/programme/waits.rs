//! `greenlift programme waits refresh`, the `gh`-backed [`ReleaseSource`] it and
//! the drive pass read releases with, and the one line that says why a
//! ticket waits.

use std::path::{Path, PathBuf};
use std::time::Duration;

use greenlift_programme::programme::analysis::{
    age_secs, open_conditions, open_invalid_waits, WaitState, WaitView,
};
use greenlift_programme::programme::frontier::format_age;
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::load::{self, Programme};
use greenlift_programme::programme::waits::{
    self as release_waits, Answer, Due, Page, Refresh, Release, ReleaseCondition, ReleaseSource,
    SourceError,
};
use serde::{Deserialize, Serialize};

use super::super::outcome::{CliError, CliOutcome};
use super::check::{load_listed, resolve_dir, say_notes, stderr_is_terminal};
use super::ci_gh::{add_auth_hint, run_timed, AUTH_HINT};
use super::drive::programme_root;
use super::{now_unix, print_stdout, programme_error, short_line, Fetch, Format};

const PAGE_SIZE: usize = 100;

/// Reads releases by running `gh api`.
pub(super) struct GhReleaseSource {
    /// The `gh` program; a field so a test can point it at a shim script.
    pub program: PathBuf,
    /// The most one `gh` child may run, whatever the condition has left.
    pub timeout: Duration,
    /// Polled while a child runs; true kills the child.
    pub interrupted: fn() -> bool,
    /// Whether each condition is named on stderr as its read starts.
    pub announce: bool,
}

impl GhReleaseSource {
    pub(super) fn quiet(interrupted: fn() -> bool) -> Self {
        Self {
            program: PathBuf::from("gh"),
            timeout: Duration::from_secs(10),
            interrupted,
            announce: false,
        }
    }
}

#[derive(Deserialize)]
struct ReleaseDocument {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

impl ReleaseSource for GhReleaseSource {
    fn page(
        &self,
        condition: &ReleaseCondition,
        page: u32,
        budget: Duration,
    ) -> Result<Page, SourceError> {
        if self.announce && page == 1 {
            eprintln!("greenlift: reading {}", condition.text());
        }
        let path = format!(
            "repos/{}/{}/releases?per_page={PAGE_SIZE}&page={page}",
            condition.owner(),
            condition.repo()
        );
        let printed = run_timed(
            &self.program,
            "gh",
            None,
            &["api", &path],
            budget.min(self.timeout),
            &self.interrupted,
        )
        .map_err(|message| {
            // The command is left out so that the cut reason starts with what
            // `gh` said, not with the request path.
            let failed = format!("gh api {path} failed: ");
            let said = match message.strip_prefix(&failed) {
                Some(said) => said.to_string(),
                None => message.replace(&format!("gh api {path} "), "gh "),
            };
            SourceError(add_auth_hint(said))
        })?;
        let documents: Vec<ReleaseDocument> = serde_json::from_str(&printed)
            .map_err(|error| SourceError(format!("unparsable release JSON: {error}")))?;
        Ok(Page {
            last: documents.len() < PAGE_SIZE,
            releases: documents
                .into_iter()
                .map(|document| Release {
                    tag: document.tag_name,
                    draft: document.draft,
                    prerelease: document.prerelease,
                })
                .collect(),
        })
    }

    fn interrupted(&self) -> bool {
        (self.interrupted)()
    }
}

/// The reason as one short line; the login hint survives the cut.
fn short_reason(reason: &str) -> String {
    match reason.strip_suffix(AUTH_HINT) {
        Some(said) => format!("{}{AUTH_HINT}", short_line(said)),
        None => short_line(reason),
    }
}

/// `<id> waits on <condition>: ...`, as `frontier`, `show` and `drive` print
/// one condition of a waiting ticket.
pub(super) fn waiting_line(id: &str, wait: &WaitView, now: i64) -> String {
    let condition: String = wait.condition.chars().filter(|c| !c.is_control()).collect();
    let checked = wait.checked_unix.map_or_else(String::new, |at| {
        format!(", checked {} ago", format_age(age_secs(now, at)))
    });
    let said = match &wait.state {
        WaitState::Unmet { latest } => format!(
            "{}{checked}",
            latest.as_deref().map_or_else(
                || "no release yet".to_string(),
                |latest| format!("latest {}", short_line(latest))
            )
        ),
        WaitState::Unknown { reason } => format!("unknown ({}){checked}", short_reason(reason)),
        WaitState::NotChecked => "not checked yet".to_string(),
        WaitState::Invalid => "not a valid condition".to_string(),
    };
    format!("{id} waits on {condition}: {said}")
}

/// The state of one unmet condition, as JSON names it.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum RowState {
    Unmet,
    Unknown,
    NotChecked,
    Invalid,
}

/// One unmet condition as `show --json` and `session --json` carry it.
#[derive(Serialize)]
pub(super) struct WaitRow {
    condition: String,
    state: RowState,
    latest: Option<String>,
    reason: Option<String>,
    checked_unix: Option<i64>,
}

impl From<&WaitView> for WaitRow {
    fn from(wait: &WaitView) -> Self {
        let (state, latest, reason) = match &wait.state {
            WaitState::Unmet { latest } => (RowState::Unmet, latest.clone(), None),
            WaitState::Unknown { reason } => (RowState::Unknown, None, Some(reason.clone())),
            WaitState::NotChecked => (RowState::NotChecked, None, None),
            WaitState::Invalid => (RowState::Invalid, None, None),
        };
        Self {
            condition: wait.condition.clone(),
            state,
            latest,
            reason,
            checked_unix: wait.checked_unix,
        }
    }
}

/// Which maps `waits refresh` reads.
pub(crate) enum RefreshTarget<'a> {
    Dir(&'a Path),
    All,
}

/// The maps of a refresh, and whether one of them could not be read.
struct Read {
    programmes: Vec<Programme>,
    unreadable: bool,
}

fn read_maps(gate: &Gate, target: &RefreshTarget<'_>, fetch: Fetch) -> Result<Read, CliError> {
    match target {
        RefreshTarget::Dir(dir) => {
            let found = resolve_dir(gate, dir, fetch)?;
            Ok(Read {
                programmes: vec![found.load(gate).map_err(programme_error)?],
                unreadable: false,
            })
        }
        RefreshTarget::All => read_all_maps(gate, fetch),
    }
}

fn read_all_maps(gate: &Gate, fetch: Fetch) -> Result<Read, CliError> {
    let root = programme_root(gate)?;
    let repos = load::repositories_with_programmes(&root).map_err(programme_error)?;
    match fetch {
        Fetch::Origin => super::fetch_all(gate, &repos),
        Fetch::LastFetch => {}
    }
    let mut read = Read {
        programmes: Vec::new(),
        unreadable: false,
    };
    for repo in repos {
        let listed = match load::programmes_of(gate, &repo) {
            Ok(listed) => listed,
            Err(error) => {
                eprintln!("greenlift: {}: {error}", repo.display());
                read.unreadable = true;
                continue;
            }
        };
        let named: Vec<String> = listed
            .notes
            .iter()
            .map(|note| format!("{}: {note}", repo.display()))
            .collect();
        say_notes(&named);
        read.unreadable |= !listed.unreadable.is_empty() || !listed.out_of_files.is_empty();
        for found in listed.found {
            match load_listed(gate, &found) {
                Ok(programme) => read.programmes.push(programme),
                Err(error) => {
                    eprintln!("greenlift: {}: {error}", found.dir().display());
                    read.unreadable = true;
                }
            }
        }
    }
    Ok(read)
}

/// The stop signals `waits refresh` records, so that answers already received
/// are kept. `SIGHUP` is among them, which `procs::interrupt` leaves alone.
#[cfg(unix)]
mod stop {
    use std::sync::atomic::{AtomicI32, Ordering};

    use greenlift_core::procs::terminal;

    use super::CliOutcome;

    static SIGNAL: AtomicI32 = AtomicI32::new(0);

    extern "C" fn record(number: i32) {
        SIGNAL.store(number, Ordering::SeqCst);
    }

    pub(super) fn defer() -> std::io::Result<()> {
        terminal::on_stop_signals(record)
    }

    pub(super) fn asked() -> bool {
        SIGNAL.load(Ordering::SeqCst) != 0
    }

    pub(super) fn outcome() -> Option<CliOutcome> {
        match SIGNAL.load(Ordering::SeqCst) {
            0 => None,
            terminal::SIGINT => Some(CliOutcome::Sigint),
            terminal::SIGHUP => Some(CliOutcome::Sighup),
            // Only the three are recorded, so this is SIGTERM.
            _ => Some(CliOutcome::Sigterm),
        }
    }
}

#[cfg(not(unix))]
mod stop {
    use super::CliOutcome;

    pub(super) fn defer() -> std::io::Result<()> {
        Ok(())
    }

    pub(super) fn asked() -> bool {
        false
    }

    pub(super) fn outcome() -> Option<CliOutcome> {
        None
    }
}

/// One answer of `waits refresh --json`.
#[derive(Serialize)]
struct RefreshRow<'a> {
    condition: &'a str,
    state: &'static str,
    latest: Option<&'a str>,
    reason: Option<&'a str>,
    checked_unix: i64,
}

/// The first line of `reason`, whole, without control characters: where a
/// person diagnoses an unknown answer, nothing of it is cut. The login hint,
/// appended after `gh`'s own lines, is kept.
fn first_line(reason: &str) -> String {
    let (said, hint) = reason
        .strip_suffix(AUTH_HINT)
        .map_or((reason, ""), |said| (said, AUTH_HINT));
    let line: String = said
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    format!("{line}{hint}")
}

/// Prints one `<condition>\t<state>\t<latest>` row per condition on stdout
/// (a JSON array with `Format::Json`) and the reasons and tally on stderr;
/// true when every answer is known and cached.
fn report(refresh: &Refresh, format: Format) -> Result<bool, CliError> {
    let (mut met, mut unmet, mut unknown) = (0, 0, 0);
    let mut complete = true;
    let mut out = String::new();
    let mut rows = Vec::new();
    for row in &refresh.rows {
        let condition = &row.entry.condition;
        let (state, latest) = match &row.entry.answer {
            Answer::Met { latest } => {
                met += 1;
                ("met", Some(latest.as_str()))
            }
            Answer::Unmet { latest } => {
                unmet += 1;
                ("unmet", latest.as_deref())
            }
            Answer::Unknown { reason } => {
                unknown += 1;
                complete = false;
                eprintln!("greenlift: {condition}: {}", first_line(reason));
                ("unknown", None)
            }
        };
        if let Some(error) = &row.write_failed {
            complete = false;
            eprintln!("greenlift: {error}");
        }
        rows.push(RefreshRow {
            condition,
            state,
            latest,
            reason: match &row.entry.answer {
                Answer::Unknown { reason } => Some(reason.as_str()),
                Answer::Met { .. } | Answer::Unmet { .. } => None,
            },
            checked_unix: row.entry.checked_unix,
        });
        let latest: String = latest
            .unwrap_or_default()
            .chars()
            .filter(|c| !c.is_control())
            .collect();
        out.push_str(&format!("{condition}\t{state}\t{latest}\n"));
    }
    match format {
        Format::Json => print_stdout(&format!("{}\n", serde_json::json!(rows)))?,
        Format::Text => print_stdout(&out)?,
    }
    eprintln!("{met} met, {unmet} unmet, {unknown} unknown");
    if refresh.interrupted {
        eprintln!("greenlift: interrupted; the remaining conditions were not read");
    }
    Ok(complete)
}

pub(crate) fn waits_refresh_command(
    target: &RefreshTarget<'_>,
    fetch: Fetch,
    format: Format,
) -> Result<CliOutcome, CliError> {
    let gate = &Gate::for_open_files();
    let read = read_maps(gate, target, fetch)?;
    // Deferred only once the maps are read: until then nothing was received
    // that a stop would lose, and the fetch stops on the usual signals.
    stop::defer().map_err(|cause| CliError::Operational {
        operation: "programme waits refresh",
        cause: Box::new(cause),
    })?;
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let conditions: Vec<&ReleaseCondition> = read
        .programmes
        .iter()
        .flat_map(|programme| open_conditions(&programme.tickets))
        .collect();
    let mut complete = !read.unreadable;
    for programme in &read.programmes {
        for (id, raw) in open_invalid_waits(&programme.tickets) {
            complete = false;
            let raw: String = raw.chars().filter(|c| !c.is_control()).collect();
            eprintln!(
                "greenlift: {}: {id}: waits_on entry `{raw}` is not a condition; \
                 see greenlift programme check {}",
                programme.slug,
                programme.dir.display()
            );
        }
    }
    if conditions.is_empty() {
        if complete {
            eprintln!("no open ticket waits on an outside release");
        }
        match format {
            Format::Json => print_stdout("[]\n")?,
            Format::Text => {}
        }
    } else {
        let source = GhReleaseSource {
            announce: stderr_is_terminal(),
            ..GhReleaseSource::quiet(stop::asked)
        };
        let refresh = release_waits::refresh(
            &release_waits::cache_dir(&state_dir),
            conditions,
            &source,
            Due::Unmet,
            now_unix(),
        );
        complete &= report(&refresh, format)?;
    }
    Ok(match stop::outcome() {
        Some(signal) => signal,
        None if complete => CliOutcome::Accepted,
        None => CliOutcome::OperationalFailure,
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::{
        first_line, release_waits, waiting_line, Answer, Due, Duration, GhReleaseSource,
        ReleaseCondition, WaitState, WaitView, AUTH_HINT, PAGE_SIZE,
    };
    use greenlift_core::test_support::{short_temp_dir, TempDir};
    use std::os::unix::fs::PermissionsExt;

    const CONDITION: &str = "github-release:o/r>=2.0";

    #[test]
    fn a_reason_keeps_its_first_line_and_the_login_hint() {
        let reason = format!("HTTP 401: Bad credentials\nTry again later{AUTH_HINT}");
        assert_eq!(
            first_line(&reason),
            format!("HTTP 401: Bad credentials{AUTH_HINT}")
        );
        assert_eq!(first_line("one\ntwo"), "one");
    }

    fn shim(tag: &str, script: &str) -> (TempDir, GhReleaseSource) {
        let scratch = short_temp_dir(tag);
        let program = scratch.join("gh");
        std::fs::write(&program, format!("#!/bin/sh\n{script}\n")).expect("shim");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let source = GhReleaseSource {
            program,
            ..GhReleaseSource::quiet(|| false)
        };
        (scratch, source)
    }

    fn answer(scratch: &TempDir, source: &GhReleaseSource) -> Answer {
        let condition = ReleaseCondition::parse(CONDITION).expect("parses");
        let done =
            release_waits::refresh(&scratch.join("waits"), [&condition], source, Due::Unmet, 1);
        done.rows[0].entry.answer.clone()
    }

    #[test]
    fn each_page_is_asked_until_one_is_short() {
        let full = vec![r#"{"tag_name":"v1.0"}"#; PAGE_SIZE].join(",");
        let (scratch, source) = shim(
            "waits-gh-pages",
            &format!(
                "echo \"$@\" >> \"$0.argv\"\ncase \"$2\" in\n*page=1) echo '[{full}]';;\n\
                 *) echo '[{{\"tag_name\":\"v2.1\"}}]';;\nesac"
            ),
        );
        assert_eq!(
            answer(&scratch, &source),
            Answer::Met {
                latest: "v2.1".into()
            }
        );
        let asked = std::fs::read_to_string(scratch.join("gh.argv")).expect("argv");
        assert_eq!(
            asked,
            "api repos/o/r/releases?per_page=100&page=1\n\
             api repos/o/r/releases?per_page=100&page=2\n"
        );
    }

    #[test]
    fn a_failing_gh_is_unknown_with_what_it_said() {
        let (scratch, source) = shim(
            "waits-gh-fail",
            "echo 'gh: Bad credentials (HTTP 401)' >&2; exit 1",
        );
        assert_eq!(
            answer(&scratch, &source),
            Answer::Unknown {
                reason: "gh: Bad credentials (HTTP 401) (run gh auth login)".into()
            }
        );
    }

    #[test]
    fn a_slow_gh_is_killed_and_unknown() {
        let (scratch, mut source) = shim("waits-gh-slow", "exec sleep 30");
        source.timeout = Duration::from_millis(100);
        let answer = answer(&scratch, &source);
        assert!(
            matches!(&answer, Answer::Unknown { reason } if reason.starts_with("gh timed out")),
            "{answer:?}"
        );
    }

    #[test]
    fn a_waiting_line_says_the_state_and_its_age() {
        let line = |state, checked_unix| {
            waiting_line(
                "t1",
                &WaitView {
                    condition: CONDITION.into(),
                    state,
                    checked_unix,
                },
                1000,
            )
        };
        let unmet = WaitState::Unmet {
            latest: Some("v1.0".into()),
        };
        assert_eq!(
            line(unmet, Some(700)),
            format!("t1 waits on {CONDITION}: latest v1.0, checked 5m ago")
        );
        let reason = format!("{}\nmore{AUTH_HINT}", "x".repeat(80));
        assert_eq!(
            line(WaitState::Unknown { reason }, Some(1000)),
            format!(
                "t1 waits on {CONDITION}: unknown ({}...{AUTH_HINT}), checked 0m ago",
                "x".repeat(50)
            )
        );
        assert_eq!(
            line(WaitState::NotChecked, None),
            format!("t1 waits on {CONDITION}: not checked yet")
        );
        assert!(line(WaitState::Invalid, None).ends_with(": not a valid condition"));
    }
}
