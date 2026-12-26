use super::super::gitgate::{Gate, ReadKey};
use super::super::model::MAP_FILE;
use super::{programme_path, read_error, ProgrammeError, GIT_TIMEOUT};
use greenlift_core::procs::{Ended, ProcessEnd, RunError};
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
        gate.note_spawn(args);
        let mut command = greenlift_core::git::git_command(repo);
        command.args(args);
        greenlift_core::procs::run_with_timeout(command, wall, None, cancel())
    })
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
                gate.note_spawn(args);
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
        gate.note_spawn(args);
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
    #[cfg(test)]
    if super::tests::OUT_OF_FILES.with(std::cell::Cell::get) {
        return Err(ProgrammeError::OutOfFiles {
            repo: repo.to_path_buf(),
        });
    }
    let walled = || {
        if interrupted() {
            return Err(Unanswered::Interrupted);
        }
        let allowed = gate.wall(GIT_TIMEOUT).ok_or(Unanswered::Cut)?;
        let output = run(allowed.limit).map_err(Unanswered::Failed)?;
        if matches!(output.ended, Ended::Cancelled) && interrupted() {
            return Err(Unanswered::Interrupted);
        }
        if allowed.shortened && matches!(output.ended, Ended::TimedOut) {
            gate.cut();
            return Err(Unanswered::Cut);
        }
        Ok(output)
    };
    let out_of_files =
        |why: &Unanswered| matches!(why, Unanswered::Failed(error) if run_out_of_files(error));
    gate.run(walled, out_of_files).map_err(|why| match why {
        Unanswered::Cut => ProgrammeError::OutOfTime {
            repo: repo.to_path_buf(),
        },
        Unanswered::Interrupted => ProgrammeError::Interrupted {
            repo: repo.to_path_buf(),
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
        ProgrammeError::OutOfFiles { repo }
    } else {
        ProgrammeError::Git {
            repo,
            detail: error.to_string(),
        }
    }
}

/// The absolute git common directory of the repository `dir` belongs to,
/// which a linked worktree shares with its main checkout.
pub fn git_common_dir(gate: &Gate, dir: &Path) -> Result<PathBuf, ProgrammeError> {
    let printed = git_stdout(
        gate,
        dir,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    Ok(PathBuf::from(printed.trim()))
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
