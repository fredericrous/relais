//! Ticket ids that cannot collide (docs/plans/2026-12-18-ticket-id-allocator.md):
//! a seeded draw of two words, reserved by a create-only push of
//! `refs/programmes/ids/<slug>/<pair>` to the forge. The forge applies one
//! create per ref, so two sessions on any machines cannot both hold a pair.
//!
//! The calculations ([`draw_pair`], [`record_message`], [`classify`]) are pure;
//! [`reserve`] is the one action and takes its generators as arguments.

use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use greenlift_core::git::git_command;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

use super::words::{ADJECTIVES, NOUNS};

/// The ref namespace a reservation lives in.
pub const REF_PREFIX: &str = "refs/programmes/ids";

/// Draws after which a run gives up: with 250,000 pairs per slug, twenty
/// clashes in a row mean the namespace is not behaving.
pub const MAX_TRIES: u32 = 20;

/// How long one push may take before it counts as an unreachable forge.
const PUSH_DEADLINE: Duration = Duration::from_secs(60);

/// The environment variable that seeds the draw, for tests.
pub const SEED_VARIABLE: &str = "GREENLIFT_ID_SEED";

/// A seeded generator when `seed` is given, else one from the OS.
pub fn generator(seed: Option<&str>) -> StdRng {
    match seed {
        Some(text) => StdRng::seed_from_u64(seed_value(text)),
        None => StdRng::from_os_rng(),
    }
}

/// A number stands for itself; any other text is folded (FNV-1a) so that the
/// same text always seeds the same draw.
fn seed_value(text: &str) -> u64 {
    text.trim().parse::<u64>().unwrap_or_else(|_| {
        text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
    })
}

/// One `<adjective>-<noun>` pair.
pub fn draw_pair(rng: &mut impl Rng) -> String {
    let adjective = ADJECTIVES[rng.random_range(0..ADJECTIVES.len())];
    let noun = NOUNS[rng.random_range(0..NOUNS.len())];
    format!("{adjective}-{noun}")
}

/// `refs/programmes/ids/<slug>/<pair>`.
pub fn ref_name(slug: &str, pair: &str) -> String {
    format!("{REF_PREFIX}/{slug}/{pair}")
}

/// What a reservation commit records.
pub struct Record<'a> {
    pub slug: &'a str,
    pub stem: &'a str,
    pub name: &'a str,
    pub session: &'a str,
    pub date: &'a str,
    pub nonce: u64,
}

/// The commit message of a reservation. The nonce keeps two reservations of
/// the same stem from being the identical commit, which a push would report
/// as "up to date", a success.
pub fn record_message(record: &Record<'_>) -> String {
    format!(
        "reserve {stem}\n\nslug: {slug}\nstem: {stem}\nname: {name}\nsession: {session}\ndate: {date}\nnonce: {nonce:016x}\n",
        stem = record.stem,
        slug = record.slug,
        name = record.name.replace('\n', " "),
        session = record.session,
        date = record.date,
        nonce = record.nonce,
    )
}

/// What one push of a reservation came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Push {
    /// The ref was created.
    Created,
    /// The id is already held: draw again.
    Taken,
    /// The forge refused for another reason; drawing again would not help.
    Refused(String),
    /// No per-ref answer: the forge could not be reached.
    Unreachable(String),
}

/// git's own exit status for the push.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    Ok,
    Failed,
}

/// Reads `git push --porcelain` output for `reference`; the output is read
/// under `LC_ALL=C`.
pub fn classify(stdout: &str, stderr: &str, reference: &str, exit: Exit) -> Push {
    let status = stdout.lines().find_map(|line| {
        let (flag, rest) = line.split_once('\t')?;
        let (refs, summary) = rest.split_once('\t').unwrap_or((rest, ""));
        refs.ends_with(&format!(":{reference}"))
            .then_some((flag, summary))
    });
    match status {
        Some(("*", _)) => Push::Created,
        Some(("=", _)) => Push::Taken,
        Some(("!", summary)) => {
            const TAKEN: [&str; 4] = [
                "stale info",
                "already exists",
                "failed to update ref",
                "cannot lock ref",
            ];
            if TAKEN.iter().any(|reason| summary.contains(reason)) {
                Push::Taken
            } else {
                Push::Refused(summary.trim().to_string())
            }
        }
        Some((_, summary)) => Push::Refused(summary.trim().to_string()),
        None if exit == Exit::Ok => {
            Push::Refused("git reported no status for the reservation".into())
        }
        // No status line: git never reached the remote, or a local
        // pre-push hook refused before it did. Only a connection failure
        // sends the follow-up to the inbox; a refusal is the person's.
        None if names_an_http_refusal(stderr) => Push::Refused(first_line(stderr)),
        None if names_a_connection_failure(stderr) => Push::Unreachable(first_line(stderr)),
        None => Push::Refused(first_line(stderr)),
    }
}

/// Whether git's stderr says the forge answered with an HTTP 4xx: git words
/// that as `unable to access ...: The requested URL returned error: 403`,
/// which is a refusal, not a connection failure.
fn names_an_http_refusal(stderr: &str) -> bool {
    stderr
        .to_ascii_lowercase()
        .contains("the requested url returned error: 4")
}

/// Whether git's stderr (read under `LC_ALL=C`) says the remote could not
/// be reached, as opposed to a hook or a rule refusing the push.
fn names_a_connection_failure(stderr: &str) -> bool {
    const UNREACHABLE: [&str; 8] = [
        "could not read from remote repository",
        "unable to access",
        "could not resolve",
        "connection refused",
        "timed out",
        "network is unreachable",
        "failed to connect",
        "connection reset",
    ];
    let lower = stderr.to_ascii_lowercase();
    UNREACHABLE.iter().any(|needle| lower.contains(needle))
}

fn first_line(stderr: &str) -> String {
    stderr
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map_or_else(|| "cannot reach the remote".to_string(), str::to_string)
}

/// A reservation read back from its ref.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reservation {
    pub pair: String,
    pub stem: String,
    pub name: String,
    pub session: String,
    pub date: String,
}

/// Separators of the listing [`LISTING_FORMAT`] asks `git for-each-ref` for.
const FIELD: char = '\u{1f}';
const RECORD: char = '\u{1e}';

/// The `for-each-ref --format` that [`parse_reservations`] reads.
pub const LISTING_FORMAT: &str = "%(refname)%1f%(contents)%1e";

/// The reservations in `listing`, one per ref of `slug`, ordered by pair. A
/// ref outside `refs/programmes/ids/<slug>/` is skipped.
pub fn parse_reservations(listing: &str, slug: &str) -> Vec<Reservation> {
    let prefix = format!("{REF_PREFIX}/{slug}/");
    let mut found: Vec<Reservation> = listing
        .split(RECORD)
        .filter_map(|record| {
            let (reference, contents) = record.trim_start().split_once(FIELD)?;
            let pair = reference.trim().strip_prefix(prefix.as_str())?;
            let field = |key: &str| {
                contents
                    .lines()
                    .find_map(|line| line.strip_prefix(key)?.strip_prefix(": "))
                    .unwrap_or_default()
                    .trim()
                    .to_string()
            };
            Some(Reservation {
                pair: pair.to_string(),
                stem: field("stem"),
                name: field("name"),
                session: field("session"),
                date: field("date"),
            })
        })
        .collect();
    found.sort_by(|left, right| left.pair.cmp(&right.pair));
    found
}

/// Days after which a reservation that reached no branch counts as expired.
pub const EXPIRY_DAYS: i64 = 7;

/// Where a reserved id stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdState {
    /// Its stem is a ticket on the remote's default branch.
    OnMain,
    /// Its stem is a ticket on this remote branch.
    OnBranch(String),
    /// Reserved, not yet on any branch, and younger than [`EXPIRY_DAYS`].
    Reserved,
    /// [`EXPIRY_DAYS`] old or more, and on no branch. The id is still never
    /// handed out again: its ref exists.
    Expired,
}

impl IdState {
    /// The state as the word `ids` prints.
    pub fn label(&self) -> String {
        match self {
            Self::OnMain => "on main".to_string(),
            Self::OnBranch(branch) => format!("on branch {branch}"),
            Self::Reserved => "reserved".to_string(),
            Self::Expired => "expired".to_string(),
        }
    }
}

/// Whether a reserved stem is on the default branch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landed {
    Yes,
    No,
}

/// The state of a reservation `age_days` old (`None` when its date does not
/// read), whose stem is `landed` or on `branch`.
pub fn id_state(age_days: Option<i64>, landed: Landed, branch: Option<&str>) -> IdState {
    if landed == Landed::Yes {
        IdState::OnMain
    } else if let Some(branch) = branch {
        IdState::OnBranch(branch.to_string())
    } else if age_days.is_some_and(|days| days >= EXPIRY_DAYS) {
        IdState::Expired
    } else {
        IdState::Reserved
    }
}

/// Why [`reserve`] did not hand out a pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The forge refused for a reason a redraw does not cure.
    Refused { tries: u32, reason: String },
    /// The forge could not be reached.
    Unreachable { tries: u32, cause: String },
    /// Every draw was taken.
    Exhausted { tries: u32 },
    /// A local git step failed before any push.
    Local { cause: String },
}

/// A reserved pair and the draws it took.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reserved {
    pub pair: String,
    pub tries: u32,
}

/// What a reservation is for, besides the pair.
pub struct Request<'a> {
    pub repo: &'a Path,
    pub remote: &'a str,
    pub slug: &'a str,
    pub name_slug: &'a str,
    pub name: &'a str,
    pub session: &'a str,
    pub date: &'a str,
}

/// Draws pairs from `pair_rng` and reserves the first the forge accepts.
/// `nonce_rng` feeds each reservation commit's nonce, so it must not be the
/// seeded one. Redraws only when the forge says the id is taken.
pub fn reserve(
    request: &Request<'_>,
    pair_rng: &mut impl Rng,
    nonce_rng: &mut impl Rng,
) -> Result<Reserved, Failure> {
    let tree = empty_tree(request.repo)?;
    for tries in 1..=MAX_TRIES {
        let pair = draw_pair(pair_rng);
        let stem = format!("{pair}-{}", request.name_slug);
        let message = record_message(&Record {
            slug: request.slug,
            stem: &stem,
            name: request.name,
            session: request.session,
            date: request.date,
            nonce: nonce_rng.random(),
        });
        let commit = commit_record(request.repo, &tree, &message)?;
        let reference = ref_name(request.slug, &pair);
        match push_create(request.repo, request.remote, &commit, &reference)? {
            Push::Created => return Ok(Reserved { pair, tries }),
            Push::Taken => {}
            Push::Refused(reason) => return Err(Failure::Refused { tries, reason }),
            Push::Unreachable(cause) => return Err(Failure::Unreachable { tries, cause }),
        }
    }
    Err(Failure::Exhausted { tries: MAX_TRIES })
}

fn local(cause: impl std::fmt::Display) -> Failure {
    Failure::Local {
        cause: cause.to_string(),
    }
}

fn empty_tree(repo: &Path) -> Result<String, Failure> {
    let output = git_command(repo)
        .arg("mktree")
        .stdin(Stdio::null())
        .output()
        .map_err(local)?;
    let tree = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if !output.status.success() || tree.is_empty() {
        return Err(local("git mktree failed"));
    }
    Ok(tree)
}

fn commit_record(repo: &Path, tree: &str, message: &str) -> Result<String, Failure> {
    let output = git_command(repo)
        .args(["commit-tree", tree, "-m", message])
        .env("GIT_AUTHOR_NAME", "greenlift")
        .env("GIT_AUTHOR_EMAIL", "greenlift@localhost")
        .env("GIT_COMMITTER_NAME", "greenlift")
        .env("GIT_COMMITTER_EMAIL", "greenlift@localhost")
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "commit.gpgsign")
        .env("GIT_CONFIG_VALUE_0", "false")
        .output()
        .map_err(local)?;
    if !output.status.success() {
        return Err(local(format!(
            "git commit-tree failed: {}",
            first_line(&String::from_utf8_lossy(&output.stderr))
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// The ssh command git runs: the caller's own `GIT_SSH_COMMAND` (or `ssh`),
/// with `BatchMode=yes` and a connect timeout unless it names them.
fn ssh_command(ambient: Option<&str>) -> String {
    let mut command = ambient
        .filter(|text| !text.trim().is_empty())
        .unwrap_or("ssh")
        .to_string();
    if !command.contains("BatchMode") {
        command.push_str(" -o BatchMode=yes");
    }
    if !command.contains("ConnectTimeout") {
        command.push_str(" -o ConnectTimeout=15");
    }
    command
}

/// Reads `pipe` to its end on a thread and sends what came of it, so the
/// caller can stop waiting at its deadline when a grandchild (ssh) keeps the
/// pipe open. A thread that panics drops its sender, which the receiver sees.
fn read_all<R: Read + Send + 'static>(pipe: Option<R>) -> Receiver<Result<String, String>> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let read = match pipe {
            Some(mut pipe) => pipe
                .read_to_end(&mut bytes)
                .map(|_| String::from_utf8_lossy(&bytes).into_owned())
                .map_err(|error| format!("reading git output failed: {error}")),
            None => Ok(String::new()),
        };
        // The receiver is gone only when the caller already gave up at its deadline.
        let _ = sender.send(read); // receiver dropped at deadline; nothing to report
    });
    receiver
}

/// The text a reader thread delivered, waiting no later than `deadline`.
fn collect(
    receiver: &Receiver<Result<String, String>>,
    deadline: Instant,
) -> Result<String, RunError> {
    match receiver.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        Ok(read) => read.map_err(RunError::Io),
        Err(RecvTimeoutError::Timeout) => Err(RunError::Io(
            "git output was still open at the deadline".to_string(),
        )),
        Err(RecvTimeoutError::Disconnected) => Err(RunError::Io(
            "the thread reading git output panicked".to_string(),
        )),
    }
}

/// Why a bounded git process gave no answer.
enum RunError {
    /// git could not be started: a local failure, the forge was never asked.
    Spawn(String),
    /// git started, but its output or its end could not be had.
    Io(String),
}

impl RunError {
    fn into_text(self) -> String {
        match self {
            Self::Spawn(text) | Self::Io(text) => text,
        }
    }
}

/// What a bounded git process printed.
struct Finished {
    success: bool,
    stdout: String,
    stderr: String,
}

/// A git command that talks to a remote without ever prompting: `args` run
/// in `repo` under `LC_ALL=C`, no terminal prompt, ssh in batch mode.
fn network_git(repo: &Path, args: &[&str]) -> Command {
    let ambient = std::env::var("GIT_SSH_COMMAND").ok();
    let mut command: Command = git_command(repo);
    command
        .args(args)
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_SSH_COMMAND", ssh_command(ambient.as_deref()))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

/// Runs `command` for at most [`PUSH_DEADLINE`]. `Err` is why it could not
/// run or be waited for, `Ok(None)` that it timed out and was killed.
fn run_bounded(mut command: Command) -> Result<Option<Finished>, RunError> {
    let mut child = command
        .spawn()
        .map_err(|error| RunError::Spawn(format!("cannot run git: {error}")))?;
    let out = read_all(child.stdout.take());
    let err = read_all(child.stderr.take());
    let deadline = Instant::now() + PUSH_DEADLINE;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() >= deadline => {
                child.kill().ok(); // it may have exited since try_wait; wait below reports the real state
                child
                    .wait()
                    .map_err(|error| RunError::Io(format!("waiting for git failed: {error}")))?;
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(error) => {
                return Err(RunError::Io(format!("waiting for git failed: {error}")));
            }
        }
    };
    let Some(status) = status else {
        return Ok(None);
    };
    let stdout = collect(&out, deadline)?;
    let stderr = collect(&err, deadline)?;
    Ok(Some(Finished {
        success: status.success(),
        stdout,
        stderr,
    }))
}

fn push_create(repo: &Path, remote: &str, commit: &str, reference: &str) -> Result<Push, Failure> {
    let lease = format!("--force-with-lease={reference}:");
    let refspec = format!("{commit}:{reference}");
    let command = network_git(repo, &["push", "--porcelain", &lease, remote, &refspec]);
    match run_bounded(command) {
        Err(RunError::Spawn(cause)) => Err(local(cause)),
        Err(RunError::Io(cause)) => Ok(Push::Unreachable(cause)),
        Ok(None) => Ok(Push::Unreachable("git push timed out".to_string())),
        Ok(Some(done)) => Ok(classify(
            &done.stdout,
            &done.stderr,
            reference,
            if done.success { Exit::Ok } else { Exit::Failed },
        )),
    }
}

/// Fetches every reservation of `slug` from `remote` into the same ref names
/// here, so [`read_reservations`] and `programme check` see them. `Err` is
/// git's reason, or that the remote could not be reached.
pub fn fetch_reservations(repo: &Path, remote: &str, slug: &str) -> Result<(), String> {
    let refspec = format!("+{REF_PREFIX}/{slug}/*:{REF_PREFIX}/{slug}/*");
    let command = network_git(repo, &["fetch", "--quiet", remote, &refspec]);
    match run_bounded(command).map_err(RunError::into_text)? {
        None => Err("git fetch timed out".to_string()),
        Some(done) if done.success => Ok(()),
        Some(done) => Err(first_line(&done.stderr)),
    }
}

/// Fetches `remote`'s branches into its remote-tracking refs.
pub fn fetch_branches(repo: &Path, remote: &str) -> Result<(), String> {
    let command = network_git(repo, &["fetch", "--quiet", remote]);
    match run_bounded(command).map_err(RunError::into_text)? {
        None => Err("git fetch timed out".to_string()),
        Some(done) if done.success => Ok(()),
        Some(done) => Err(first_line(&done.stderr)),
    }
}

/// Whether `repo` has a remote named `remote`.
pub fn remote_exists(repo: &Path, remote: &str) -> bool {
    git_output(repo, &["remote", "get-url", remote]).is_ok()
}

fn git_output(repo: &Path, args: &[&str]) -> Result<String, String> {
    let output = git_command(repo)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("cannot run git: {error}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(first_line(&String::from_utf8_lossy(&output.stderr)))
    }
}

/// The reservations of `slug` among the refs held here, ordered by pair.
pub fn read_reservations(repo: &Path, slug: &str) -> Result<Vec<Reservation>, String> {
    let format = format!("--format={LISTING_FORMAT}");
    let listing = git_output(
        repo,
        &["for-each-ref", &format, &format!("{REF_PREFIX}/{slug}/")],
    )?;
    Ok(parse_reservations(&listing, slug))
}

/// The ticket stems of `slug` on `remote`'s default branch as last fetched:
/// `<remote>/HEAD`, else `<remote>/main`, else `<remote>/master`.
pub fn stems_on_default_branch(repo: &Path, remote: &str, slug: &str) -> BTreeSet<String> {
    let head = git_output(
        repo,
        &[
            "symbolic-ref",
            "-q",
            "--short",
            &format!("refs/remotes/{remote}/HEAD"),
        ],
    )
    .ok()
    .map(|name| name.trim().to_string());
    let candidates = head
        .into_iter()
        .chain([format!("{remote}/main"), format!("{remote}/master")]);
    let relative = format!("docs/programmes/{slug}/");
    for candidate in candidates {
        let Ok(listing) = git_output(
            repo,
            &[
                "ls-tree",
                "--name-only",
                "--full-name",
                &format!("refs/remotes/{candidate}"),
                &relative,
            ],
        ) else {
            continue;
        };
        return listing
            .lines()
            .filter_map(|path| path.strip_prefix(relative.as_str()))
            .filter_map(|name| name.strip_suffix(".md"))
            .map(str::to_string)
            .collect();
    }
    BTreeSet::new()
}

/// A branch of `remote` whose history touched `<stem>.md` of `slug`, by name
/// without the remote's prefix: the first in name order.
pub fn branch_holding(repo: &Path, remote: &str, slug: &str, stem: &str) -> Option<String> {
    let path = format!("docs/programmes/{slug}/{stem}.md");
    let touched = git_output(
        repo,
        &[
            "log",
            &format!("--remotes={remote}"),
            "-1",
            "--format=%H",
            "--",
            &path,
        ],
    )
    .ok()?;
    let commit = touched.trim();
    if commit.is_empty() {
        return None;
    }
    let containing = git_output(
        repo,
        &[
            "branch",
            "-r",
            "--format=%(refname:short)",
            "--contains",
            commit,
        ],
    )
    .ok()?;
    let prefix = format!("{remote}/");
    let mut branches: Vec<&str> = containing
        .lines()
        .map(str::trim)
        .filter_map(|name| name.strip_prefix(prefix.as_str()))
        .filter(|name| *name != "HEAD")
        .collect();
    branches.sort_unstable();
    branches.first().map(|name| (*name).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::programme::words::is_word_id;

    const REF: &str = "refs/programmes/ids/follow-ups/amber-otter";

    fn line(flag: &str, summary: &str) -> String {
        format!("To origin\n{flag}\tabc:{REF}\t{summary}\nDone\n")
    }

    #[test]
    fn a_created_ref_is_a_reservation() {
        let out = line("*", "[new reference]");
        assert_eq!(classify(&out, "", REF, Exit::Ok), Push::Created);
    }

    #[test]
    fn a_ref_that_exists_is_taken_for_each_wording_git_uses() {
        for reason in [
            "[rejected] (stale info)",
            "[rejected] (already exists)",
            "[remote rejected] (failed to update ref)",
            "[remote rejected] (cannot lock ref 'x': reference already exists)",
        ] {
            assert_eq!(
                classify(&line("!", reason), "", REF, Exit::Failed),
                Push::Taken,
                "{reason}"
            );
        }
    }

    /// These two wordings do not say that the ref exists, and still count as
    /// taken on purpose: a forge may answer the loser of two simultaneous
    /// creates with either, once its lease check has passed. A redraw cures
    /// that. When the cause is something else (a lock left by a crash), the
    /// cost of the wrong guess is bounded by [`MAX_TRIES`].
    #[test]
    fn a_ref_the_forge_could_not_update_is_taken_since_a_race_loser_sees_it() {
        for reason in [
            "[remote rejected] (failed to update ref)",
            "[remote rejected] (cannot lock ref 'x')",
        ] {
            assert_eq!(
                classify(&line("!", reason), "", REF, Exit::Failed),
                Push::Taken,
                "{reason}"
            );
        }
    }

    #[test]
    fn another_reject_is_refused_without_a_redraw() {
        let out = line("!", "[remote rejected] (pre-receive hook declined)");
        assert_eq!(
            classify(&out, "", REF, Exit::Failed),
            Push::Refused("[remote rejected] (pre-receive hook declined)".into())
        );
    }

    #[test]
    fn no_status_line_and_a_failed_git_is_an_unreachable_forge() {
        assert_eq!(
            classify("", "\nfatal: unable to access remote\n", REF, Exit::Failed),
            Push::Unreachable("fatal: unable to access remote".into())
        );
    }

    #[test]
    fn an_http_4xx_from_the_forge_is_refused_not_unreachable() {
        let stderr = "fatal: unable to access 'https://forge/x.git/': The requested URL returned error: 403\n";
        assert_eq!(
            classify("", stderr, REF, Exit::Failed),
            Push::Refused(stderr.trim().into())
        );
    }

    #[test]
    fn a_local_hook_refusal_with_no_status_line_is_refused_not_unreachable() {
        let stderr = "push refused: gates failed\nerror: failed to push some refs to 'origin'\n";
        assert_eq!(
            classify("", stderr, REF, Exit::Failed),
            Push::Refused("push refused: gates failed".into())
        );
    }

    #[test]
    fn the_same_seed_draws_the_same_pairs_and_every_pair_is_listed() {
        let mut first = generator(Some("42"));
        let mut second = generator(Some("42"));
        for _ in 0..20 {
            let pair = draw_pair(&mut first);
            assert_eq!(pair, draw_pair(&mut second));
            assert!(is_word_id(&pair), "{pair}");
        }
        let mut other = generator(Some("43"));
        assert_ne!(draw_pair(&mut generator(Some("42"))), draw_pair(&mut other));
    }

    #[test]
    fn the_record_names_slug_stem_name_session_date_and_nonce() {
        let message = record_message(&Record {
            slug: "follow-ups",
            stem: "amber-otter-x",
            name: "X",
            session: "s1",
            date: "2026-12-18",
            nonce: 255,
        });
        for part in [
            "slug: follow-ups",
            "stem: amber-otter-x",
            "name: X",
            "session: s1",
            "date: 2026-12-18",
            "nonce: 00000000000000ff",
        ] {
            assert!(message.contains(part), "{part}");
        }
    }

    #[test]
    fn batch_mode_is_added_once_and_the_callers_command_kept() {
        assert_eq!(
            ssh_command(None),
            "ssh -o BatchMode=yes -o ConnectTimeout=15"
        );
        assert_eq!(
            ssh_command(Some("ssh -o BatchMode=yes")),
            "ssh -o BatchMode=yes -o ConnectTimeout=15"
        );
    }

    #[test]
    fn a_listing_reads_back_each_reservation_of_the_slug() {
        let listing = format!(
            "refs/programmes/ids/demo/amber-otter{f}reserve amber-otter-x\n\nslug: demo\nstem: amber-otter-x\nname: X y\nsession: s1\ndate: 2026-12-18\nnonce: 00\n{r}\nrefs/programmes/ids/other/bold-fox{f}stem: bold-fox-z\n{r}",
            f = FIELD,
            r = RECORD
        );
        assert_eq!(
            parse_reservations(&listing, "demo"),
            vec![Reservation {
                pair: "amber-otter".into(),
                stem: "amber-otter-x".into(),
                name: "X y".into(),
                session: "s1".into(),
                date: "2026-12-18".into(),
            }]
        );
    }

    #[test]
    fn a_state_is_main_then_branch_then_age() {
        assert_eq!(id_state(Some(30), Landed::Yes, Some("b")), IdState::OnMain);
        assert_eq!(
            id_state(Some(30), Landed::No, Some("b")).label(),
            "on branch b"
        );
        assert_eq!(id_state(Some(6), Landed::No, None), IdState::Reserved);
        assert_eq!(id_state(Some(7), Landed::No, None), IdState::Expired);
        assert_eq!(id_state(None, Landed::No, None), IdState::Reserved);
    }
}
