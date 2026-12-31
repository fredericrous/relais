use super::super::gitgate::{Ceiling, Gate, ReadKey};
use super::super::model::MAP_FILE;
use super::{programme_path, read_error, ProgrammeError, GIT_TIMEOUT};
use greenlift_core::procs::{Captured, Ended, ProcessEnd, RunError};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The ticket ids (stems of the `.md` files other than `map.md`) directly
/// in `<checkout>/docs/programmes/<slug>` on disk: the branch's own
/// listing, whatever source the programme itself is read from. A directory
/// absent on disk lists nothing.
pub fn branch_ticket_ids(checkout: &Path, slug: &str) -> Result<BTreeSet<String>, ProgrammeError> {
    let dir = programme_path(checkout, slug);
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(e) => return Err(read_error(&dir)(e)),
    };
    let mut ids = BTreeSet::new();
    for entry in entries {
        let entry = entry.map_err(read_error(&dir))?;
        // As `Programme::load` lists tickets: a symlink to a file counts.
        if !entry.path().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == MAP_FILE {
            continue;
        }
        if let Some(id) = name.strip_suffix(".md") {
            ids.insert(id.to_string());
        }
    }
    Ok(ids)
}

/// The merge-base of `HEAD` and `rev` in `checkout`, as a commit id.
pub fn merge_base(gate: &Gate, checkout: &Path, rev: &str) -> Result<String, ProgrammeError> {
    // git's own words first (a timeout reads as one), then the likely cause.
    let base = git_stdout(
        gate,
        checkout,
        &["merge-base", "--end-of-options", "HEAD", rev],
    )
    .map_err(|e| match e {
        ProgrammeError::Git { repo, detail } => ProgrammeError::Git {
            repo,
            detail: format!(
                "merge-base HEAD {rev}: {}; is {rev} a ref sharing history with HEAD?",
                detail.trim_end_matches(": ")
            ),
        },
        other => other,
    })?;
    Ok(base.trim().to_string())
}

/// The ticket ids (stems of the `.md` files directly in
/// `docs/programmes/<slug>`, `map.md` aside) that the tree of `rev` holds.
pub fn ticket_stems_at(
    gate: &Gate,
    checkout: &Path,
    slug: &str,
    rev: &str,
) -> Result<BTreeSet<String>, ProgrammeError> {
    let relative = format!("docs/programmes/{slug}/");
    let names = git_stdout(
        gate,
        checkout,
        &[
            "ls-tree",
            "--name-only",
            "-z",
            "--full-name",
            "--end-of-options",
            rev,
            &relative,
        ],
    )?;
    Ok(names
        .split('\0')
        .filter_map(|path| path.strip_prefix(relative.as_str()))
        .filter(|name| !name.contains('/') && *name != MAP_FILE)
        .filter_map(|name| name.strip_suffix(".md"))
        .map(str::to_string)
        .collect())
}

/// Why a bare word pair names no single ticket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unresolved {
    /// No ticket stem is the pair or starts with `<pair>-`.
    NoMatch,
    /// Several do (only a hand-made file makes that); each stem, sorted.
    Ambiguous(Vec<String>),
}

/// The one resolver every programme verb that takes a ticket id uses. A bare
/// `<adjective>-<noun>` pair maps to the one stem equal to it or starting
/// with `<pair>-`; anything else, a full stem included, is returned
/// unchanged for the caller's own lookup to judge.
pub fn resolve_ticket<'a>(
    given: &str,
    stems: impl IntoIterator<Item = &'a str>,
) -> Result<String, Unresolved> {
    let is_bare_pair = super::super::words::word_pair(given)
        .is_some_and(|(adjective, noun)| given.len() == adjective.len() + 1 + noun.len());
    if !is_bare_pair {
        return Ok(given.to_string());
    }
    let prefix = format!("{given}-");
    let mut matches: Vec<String> = stems
        .into_iter()
        .filter(|stem| *stem == given || stem.starts_with(&prefix))
        .map(str::to_string)
        .collect();
    matches.sort();
    matches.dedup();
    match matches.len() {
        0 => Err(Unresolved::NoMatch),
        1 => Ok(matches.remove(0)),
        _ => Err(Unresolved::Ambiguous(matches)),
    }
}

/// The ticket ids (stems of the `.md` files directly in
/// `docs/programmes/<slug>`, `map.md` aside) that `rev` added since the
/// merge-base of `HEAD` and `rev`, git being run in `checkout`. Renames
/// are not followed: a file renamed on `rev` is an addition under its new
/// name.
pub fn added_since_merge_base(
    gate: &Gate,
    checkout: &Path,
    slug: &str,
    rev: &str,
) -> Result<BTreeSet<String>, ProgrammeError> {
    let base = merge_base(gate, checkout, rev)?;
    let base = base.as_str();
    let relative = format!("docs/programmes/{slug}/");
    let names = git_stdout(
        gate,
        checkout,
        &[
            "diff",
            "--no-renames",
            "--name-only",
            "--diff-filter=A",
            &format!("--relative={relative}"),
            "-z",
            "--end-of-options",
            base,
            rev,
            "--",
            &relative,
        ],
    )?;
    Ok(names
        .split('\0')
        .filter(|name| !name.contains('/') && *name != MAP_FILE)
        .filter_map(|name| name.strip_suffix(".md"))
        .map(str::to_string)
        .collect())
}

/// What `git <args>` prints in `repo`.
pub(super) fn git_stdout(
    gate: &Gate,
    repo: &Path,
    args: &[&str],
) -> Result<String, ProgrammeError> {
    run_git(gate, repo, |wall| {
        #[cfg(test)]
        let _running = gate.note_spawn(repo, args)?;
        let mut command = greenlift_core::git::git_command(repo);
        command.args(args);
        greenlift_core::procs::run_with_timeout(command, wall, None, cancel())
    })
}

/// What `git <args>` answers in `repo`, for a command whose caller must
/// tell "no" from no answer: what it printed on exit 0, `None` on the status
/// `no`, and an error that names the command for everything else.
pub fn git_answer(
    gate: &Gate,
    repo: &Path,
    args: &[&str],
    no: i32,
) -> Result<Option<String>, ProgrammeError> {
    let end = git_ended_with(gate, repo, args, &[0, no])?;
    Ok(end.ended.succeeded().then_some(end.stdout))
}

/// [`git_answer`] for a command that has no "no": what it printed on exit 0,
/// and an error that names the command for everything else.
pub fn git_output(gate: &Gate, repo: &Path, args: &[&str]) -> Result<String, ProgrammeError> {
    Ok(git_ended_with(gate, repo, args, &[0])?.stdout)
}

/// Runs `git <args>` to one of the statuses `answers`.
fn git_ended_with(
    gate: &Gate,
    repo: &Path,
    args: &[&str],
    answers: &[i32],
) -> Result<ProcessEnd, ProgrammeError> {
    let command = one_line(&format!("git {}", args.join(" ")));
    let end = run_git_ended(gate, repo, |wall| {
        #[cfg(test)]
        let _running = gate.note_spawn(repo, args)?;
        let mut git = greenlift_core::git::git_command(repo);
        git.args(args);
        greenlift_core::procs::run_with_timeout(git, wall, None, cancel())
    })
    .map_err(|error| naming(error, &command))?;
    answered_with(repo, &command, answers, end)
}

/// `end` when `command` exited with one of `answers` and its whole output was
/// read; else why it gave no answer.
fn answered_with(
    repo: &Path,
    command: &str,
    answers: &[i32],
    end: ProcessEnd,
) -> Result<ProcessEnd, ProgrammeError> {
    let answered = matches!(end.ended, Ended::Exited(code) if answers.contains(&code));
    let why = match &end.captured {
        Captured::Complete if answered => return Ok(end),
        Captured::Partial { detail } if answered => {
            format!("output cut short: {}", one_line(detail))
        }
        Captured::Complete | Captured::Partial { .. } => {
            let said = one_line(&end.stderr);
            if said.is_empty() {
                end.ended.describe()
            } else {
                format!("{}: {said}", end.ended.describe())
            }
        }
    };
    Err(ProgrammeError::Git {
        repo: repo.to_path_buf(),
        detail: format!("{command}: {why}"),
    })
}

/// `error` with `command` in its message; it keeps its kind.
fn naming(error: ProgrammeError, command: &str) -> ProgrammeError {
    let named = Some(command.to_string());
    match error {
        ProgrammeError::OutOfTime { repo, .. } => ProgrammeError::OutOfTime {
            repo,
            command: named,
        },
        ProgrammeError::Interrupted { repo, .. } => ProgrammeError::Interrupted {
            repo,
            command: named,
        },
        ProgrammeError::Git { repo, detail } => ProgrammeError::Git {
            repo,
            detail: format!("{command}: {}", one_line(&detail)),
        },
        ProgrammeError::OutOfFiles { repo, .. } => ProgrammeError::OutOfFiles {
            repo,
            command: named,
        },
        other @ (ProgrammeError::Read { .. } | ProgrammeError::Layout { .. }) => other,
    }
}

fn one_line(text: &str) -> String {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    lines.join(" ")
}

/// The full id of a git object: 40 (SHA-1) or 64 (SHA-256) hex digits. A
/// ref or an abbreviation is not one, so what is read by it cannot change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ObjectId(String);

impl ObjectId {
    /// The id `printed` is, less surrounding white space.
    pub(super) fn parse(printed: &str) -> Option<Self> {
        let id = printed.trim();
        (matches!(id.len(), 40 | 64) && id.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| Self(id.to_string()))
    }

    /// [`Self::parse`] of what git printed in `repo`; anything else is an
    /// error of that read.
    pub(super) fn printed_in(repo: &Path, printed: &str) -> Result<Self, ProgrammeError> {
        Self::parse(printed).ok_or_else(|| ProgrammeError::Git {
            repo: repo.to_path_buf(),
            detail: format!("not a full object id: {:?}", printed.trim()),
        })
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

/// What `git <args>` prints in `repo`, given `stdin`, for a read that names
/// git objects by `ids` only: no ref, no HEAD, no working tree. Its answer
/// cannot change, so `gate` remembers it (see [`is_whole_answer`]) and does
/// not ask again. The one path to that memo.
pub(super) fn git_objects(
    gate: &Gate,
    repo: &Path,
    ids: &[&ObjectId],
    args: &[&str],
    stdin: Option<String>,
) -> Result<String, ProgrammeError> {
    debug_assert!(
        ids.iter().all(|id| {
            args.iter().any(|arg| arg.contains(id.as_str()))
                || stdin.as_ref().is_some_and(|s| s.contains(id.as_str()))
        }),
        "an id the read does not name: {args:?}"
    );
    let key = ReadKey {
        repo: repo.to_path_buf(),
        args: args.iter().map(|arg| (*arg).to_string()).collect(),
        stdin,
    };
    let output = match gate.remembered(&key) {
        Some(output) => output,
        None => {
            let output = run_git_ended(gate, repo, |wall| {
                #[cfg(test)]
                let _running = gate.note_spawn(repo, args)?;
                let mut command = greenlift_core::git::git_command(repo);
                command.args(args);
                let input = key.stdin.as_ref().map(|s| s.as_bytes().to_vec());
                greenlift_core::procs::run_with_timeout(command, wall, input, cancel())
            })?;
            if is_whole_answer(args, &output) {
                gate.remember(key, output.clone());
            }
            output
        }
    };
    if !output.ended.succeeded() {
        return Err(git_failed(repo, &output));
    }
    Ok(output.stdout)
}

/// What `git <args>` prints in `repo`, given `input` on stdin.
pub(super) fn git_stdout_with_input(
    gate: &Gate,
    repo: &Path,
    args: &[&str],
    input: String,
) -> Result<String, ProgrammeError> {
    let input = input.into_bytes();
    run_git(gate, repo, |wall| {
        #[cfg(test)]
        let _running = gate.note_spawn(repo, args)?;
        let mut command = greenlift_core::git::git_command(repo);
        command.args(args);
        greenlift_core::procs::run_with_timeout(command, wall, Some(input.clone()), cancel())
    })
}

/// The contents `git cat-file --batch` printed, one per object asked, in
/// order: `None` for an object it reported missing. Each entry is a header
/// `<sha> <type> <size>`, `<size>` bytes, and a newline.
pub(super) fn batch_contents(printed: &str) -> Vec<Option<String>> {
    let mut contents = Vec::new();
    let mut rest = printed;
    while let Some((header, after)) = rest.split_once('\n') {
        let size = header
            .rsplit(' ')
            .next()
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|_| !header.ends_with(" missing"));
        match size.and_then(|size| after.get(..size).map(|body| (size, body))) {
            Some((size, body)) => {
                contents.push(Some(body.to_string()));
                rest = after.get(size + 1..).unwrap_or_default();
            }
            None => {
                contents.push(None);
                rest = after;
            }
        }
    }
    contents
}

/// Whether `output` is all git will ever say: a whole output with exit 0, or
/// the exit 1 of `merge-tree` (a conflict). A `cat-file --batch` that reports
/// an object missing is not: the object may arrive.
fn is_whole_answer(args: &[&str], output: &ProcessEnd) -> bool {
    let answered = match output.ended {
        Ended::Exited(0) => {
            !args.starts_with(&["cat-file", "--batch"])
                || batch_contents(&output.stdout).iter().all(Option::is_some)
        }
        Ended::Exited(1) => args.first() == Some(&"merge-tree"),
        Ended::Exited(_) | Ended::TimedOut | Ended::Cancelled | Ended::Signalled => false,
    };
    answered && output.captured.is_complete()
}

/// Runs one git process under a permit of `gate` and reads its stdout: a process that could
/// not start for lack of file descriptors is tried once more alone, and
/// then is [`ProgrammeError::OutOfFiles`]. `run` may run twice, so it must
/// only start a git command that reads, and end it within the wall it is
/// given.
pub(super) fn run_git(
    gate: &Gate,
    repo: &Path,
    run: impl FnMut(Duration) -> Result<ProcessEnd, RunError>,
) -> Result<String, ProgrammeError> {
    let output = run_git_ended(gate, repo, run)?;
    if !output.ended.succeeded() {
        return Err(git_failed(repo, &output));
    }
    Ok(output.stdout)
}

/// [`run_git`] without the judgement of the exit status: the caller reads
/// the [`ProcessEnd`], for a git command whose non-zero exit is an answer.
/// The wall is [`GIT_TIMEOUT`], or less on a gate with little budget left;
/// a cut is [`ProgrammeError::OutOfTime`].
pub(super) fn run_git_ended(
    gate: &Gate,
    repo: &Path,
    mut run: impl FnMut(Duration) -> Result<ProcessEnd, RunError>,
) -> Result<ProcessEnd, ProgrammeError> {
    let ran = run_git_refusable(gate, Ceiling::Git, repo, |wall| run(wall).map(Started::Ran))?;
    match ran {
        Some(output) => Ok(output),
        // `run` above never refuses.
        None => Err(ProgrammeError::Git {
            repo: repo.to_path_buf(),
            detail: "refused to start".to_string(),
        }),
    }
}

/// Whether a run under [`run_git_refusable`] started git.
pub(super) enum Started {
    Ran(ProcessEnd),
    /// Ran under a limit of the caller's own, tighter than the gate's: its
    /// timeout is the caller's, never a cut of the gate's budget.
    RanTighter(ProcessEnd),
    /// The caller's own limit let nothing start (under the permit).
    Refused,
}

/// [`run_git_ended`] for a run that may refuse to start under its permit,
/// which answers `None`; the permit is counted against `ceiling`.
pub(super) fn run_git_refusable(
    gate: &Gate,
    ceiling: Ceiling,
    repo: &Path,
    mut run: impl FnMut(Duration) -> Result<Started, RunError>,
) -> Result<Option<ProcessEnd>, ProgrammeError> {
    #[cfg(test)]
    if gate.out_of_files.load(std::sync::atomic::Ordering::SeqCst) {
        return Err(ProgrammeError::OutOfFiles {
            repo: repo.to_path_buf(),
            command: None,
        });
    }
    let walled = || {
        // Each git of a load leads a group of its own, which no Ctrl-C
        // reaches: a second signal must not end this process before the
        // wait has killed it.
        let _reading = greenlift_core::procs::interrupt::reading();
        if interrupted() {
            return Err(Unanswered::Interrupted);
        }
        let allowed = gate.wall(GIT_TIMEOUT).ok_or(Unanswered::Cut)?;
        let (output, tighter) = match run(allowed.limit).map_err(Unanswered::Failed)? {
            Started::Ran(output) => (output, false),
            Started::RanTighter(output) => (output, true),
            Started::Refused => return Ok(None),
        };
        if matches!(output.ended, Ended::Cancelled) && interrupted() {
            return Err(Unanswered::Interrupted);
        }
        if allowed.shortened && !tighter && matches!(output.ended, Ended::TimedOut) {
            gate.cut();
            return Err(Unanswered::Cut);
        }
        Ok(Some(output))
    };
    let out_of_files =
        |why: &Unanswered| matches!(why, Unanswered::Failed(error) if run_out_of_files(error));
    gate.run_within(ceiling, walled, out_of_files)
        .map_err(|why| match why {
            Unanswered::Cut => ProgrammeError::OutOfTime {
                repo: repo.to_path_buf(),
                command: None,
            },
            Unanswered::Interrupted => ProgrammeError::Interrupted {
                repo: repo.to_path_buf(),
                command: None,
            },
            Unanswered::Failed(error) => run_failed(repo, &error),
        })
}

/// Why a gated git run has no [`ProcessEnd`].
enum Unanswered {
    Cut,
    /// A signal the command defers came: no git starts, a running one ends.
    Interrupted,
    Failed(RunError),
}

/// What ends a git of a load at once: the flag a command that defers
/// `SIGINT` and `SIGTERM` raises when one comes (a drive's), never raised
/// in a command that does not defer them.
pub(super) fn cancel() -> Option<&'static std::sync::atomic::AtomicBool> {
    Some(greenlift_core::procs::interrupt::flag())
}

fn interrupted() -> bool {
    greenlift_core::procs::interrupt::flag().load(std::sync::atomic::Ordering::SeqCst)
}

/// The error of a git process that did not end with exit 0.
pub(super) fn git_failed(repo: &Path, output: &ProcessEnd) -> ProgrammeError {
    ProgrammeError::Git {
        repo: repo.to_path_buf(),
        detail: format!("{}: {}", output.ended.describe(), output.stderr.trim()),
    }
}

/// Whether a git run failed for lack of file descriptors, read on the io
/// error before it is turned into text.
pub(super) fn run_out_of_files(error: &RunError) -> bool {
    match error {
        RunError::Spawn(e) | RunError::Wait(e) | RunError::PromptWrite(e) => {
            super::super::gitgate::is_out_of_files(e)
        }
        RunError::ReaderPanicked(_) => false,
    }
}

pub(super) fn run_failed(repo: &Path, error: &RunError) -> ProgrammeError {
    let repo = repo.to_path_buf();
    if run_out_of_files(error) {
        ProgrammeError::OutOfFiles {
            repo,
            command: None,
        }
    } else {
        ProgrammeError::Git {
            repo,
            detail: error.to_string(),
        }
    }
}

/// The absolute git common directory of the repository `dir` belongs to,
/// which a linked worktree shares with its main checkout. `gate` remembers
/// it, and answers from memory only while `dir` is a directory.
pub fn git_common_dir(gate: &Gate, dir: &Path) -> Result<PathBuf, ProgrammeError> {
    if let Some(common) = gate.remembered_common_dir(dir).filter(|_| dir.is_dir()) {
        return Ok(common);
    }
    let printed = git_stdout(
        gate,
        dir,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    let common = PathBuf::from(printed.trim());
    gate.remember_common_dir(dir.to_path_buf(), common.clone());
    Ok(common)
}

/// The main checkout of the repository `dir` belongs to: the parent of the
/// git common directory, which a linked worktree shares with it.
pub fn main_checkout(gate: &Gate, dir: &Path) -> Result<PathBuf, ProgrammeError> {
    let common = git_common_dir(gate, dir)?;
    let is_dot_git = common.file_name().is_some_and(|name| name == ".git");
    match common.parent() {
        Some(parent) if is_dot_git => Ok(parent.to_path_buf()),
        _ => Ok(common),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use greenlift_core::procs::GroupKill;

    fn ended(ended: Ended, stderr: &str) -> ProcessEnd {
        ProcessEnd {
            ended,
            stdout: "out\n".to_string(),
            stderr: stderr.to_string(),
            group: GroupKill::NothingLeft,
            captured: Captured::Complete,
        }
    }

    fn read(end: ProcessEnd) -> Result<Option<String>, ProgrammeError> {
        let end = answered_with(Path::new("/r"), "git grep -l x", &[0, 1], end)?;
        Ok(end.ended.succeeded().then_some(end.stdout))
    }

    #[test]
    fn exit_0_and_the_named_status_are_the_only_answers() {
        assert_eq!(
            read(ended(Ended::Exited(0), "")).unwrap().as_deref(),
            Some("out\n")
        );
        assert_eq!(read(ended(Ended::Exited(1), "")).unwrap(), None);
        for (end, why) in [
            (Ended::Exited(128), "exit 128"),
            (Ended::TimedOut, "timed out"),
            (Ended::Signalled, "no exit status"),
            (Ended::Cancelled, "cancelled"),
        ] {
            let error = read(ended(end, "")).unwrap_err().to_string();
            assert_eq!(error, format!("git failed in /r: git grep -l x: {why}"));
        }
    }

    #[test]
    fn an_output_cut_short_is_no_answer() {
        for code in [0, 1] {
            let mut end = ended(Ended::Exited(code), "");
            end.captured = Captured::Partial {
                detail: "a pipe stayed open".to_string(),
            };
            let error = read(end).unwrap_err().to_string();
            assert!(error.contains("output cut short"), "{error}");
        }
    }

    #[test]
    fn a_several_line_stderr_is_one_line_naming_the_command() {
        let end = ended(Ended::Exited(128), "fatal: a\n  hint: b\n\n");
        assert_eq!(
            read(end).unwrap_err().to_string(),
            "git failed in /r: git grep -l x: exit 128: fatal: a hint: b"
        );
    }

    #[test]
    fn running_out_of_files_keeps_its_kind_and_names_the_command() {
        let error = ProgrammeError::OutOfFiles {
            repo: PathBuf::from("/r"),
            command: None,
        };
        let named = naming(error, "git show x");
        assert!(named.is_out_of_files(), "{named}");
        assert_eq!(
            named.to_string(),
            "git failed in /r: git show x: too many open files"
        );
    }

    #[test]
    fn a_cut_keeps_its_kind_and_names_the_command() {
        let gate = Gate::new(1).budgeted(Duration::ZERO);
        let args = ["remote", "get-url", "origin"];
        let error = git_answer(&gate, Path::new("/r"), &args, 2).unwrap_err();
        assert!(error.is_out_of_time(), "{error}");
        assert_eq!(
            error.to_string(),
            "git failed in /r: git remote get-url origin: out of time"
        );
    }
}
