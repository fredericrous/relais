// holds-until: 2027-03-01 — the programme command surface is split into a module per command once the fleet-orchestrator tickets settle
//! Reading a programme from disk or from origin's default branch, choosing
//! between them (SPEC §31), and its branches from git. The one module of
//! this crate area that does I/O; it never writes a map, and its one write
//! is the remote-tracking refs `fetch_origin` updates.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use std::time::Duration;

use greenlift_core::procs::{Ended, ProcessEnd, RunError};

use super::gitgate::Gate;
use super::merge_driver::shell_quote;

use super::analysis;
use super::claim;
use super::model::{MapDoc, Problem, Status, Ticket, MAP_FILE};
use super::parse::{parse_map, parse_ticket};
use super::sections::prose_lines;

/// Why a programme could not be read at all.
#[derive(Debug)]
pub enum ProgrammeError {
    Read {
        path: PathBuf,
        cause: std::io::Error,
    },
    /// The directory is not `<repository>/docs/programmes/<slug>`.
    Layout {
        dir: PathBuf,
    },
    Git {
        repo: PathBuf,
        detail: String,
    },
    /// A git process could not start for lack of file descriptors (EMFILE
    /// or ENFILE), even alone after the git gate drained.
    OutOfFiles {
        repo: PathBuf,
    },
}

impl ProgrammeError {
    /// Whether git could not start for lack of file descriptors.
    pub fn is_out_of_files(&self) -> bool {
        matches!(self, Self::OutOfFiles { .. })
    }
}

impl std::fmt::Display for ProgrammeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Read { path, cause } => write!(f, "cannot read {}: {cause}", path.display()),
            Self::Layout { dir } => write!(
                f,
                "{} is not a programme directory: expected <repository>/docs/programmes/<slug>",
                dir.display()
            ),
            Self::Git { repo, detail } => {
                write!(f, "git failed in {}: {detail}", repo.display())
            }
            Self::OutOfFiles { repo } => {
                write!(f, "git failed in {}: too many open files", repo.display())
            }
        }
    }
}

impl std::error::Error for ProgrammeError {}

fn read_error(path: &Path) -> impl FnOnce(std::io::Error) -> ProgrammeError + '_ {
    |cause| ProgrammeError::Read {
        path: path.to_path_buf(),
        cause,
    }
}

/// Listing refs reads local files; a git that has not answered by now is stuck.
const GIT_TIMEOUT: Duration = Duration::from_secs(30);

/// A programme as its files state it.
#[derive(Debug)]
pub struct Programme {
    /// The directory as the caller named it, for messages.
    pub dir: PathBuf,
    /// The directory's name, which names the branches.
    pub slug: String,
    /// The main checkout of the repository that holds the map, even when
    /// the map is read from a linked worktree.
    pub repo_dir: PathBuf,
    /// The parent of the map's repository: where `repos` entries live.
    pub root: PathBuf,
    pub map: MapDoc,
    pub tickets: BTreeMap<String, Ticket>,
    /// Ticket files that did not parse into a ticket.
    pub unreadable: BTreeSet<String>,
    /// Whether the map has a `## Handoff` heading (SPEC §31), read from the
    /// text this load already holds, so no caller reads the map again.
    pub handoff: bool,
    file_problems: Vec<Problem>,
    /// What each distinct `repos` name the tickets write resolves to; filled
    /// on first use, see `Programme::checkouts`.
    checkouts: OnceLock<NameResolution>,
}

impl Programme {
    pub fn load(gate: &Gate, dir: &Path) -> Result<Self, ProgrammeError> {
        let canonical = dir.canonicalize().map_err(read_error(dir))?;
        let layout = || ProgrammeError::Layout {
            dir: dir.to_path_buf(),
        };
        let name_of = |path: &Path| path.file_name().map(|n| n.to_string_lossy().into_owned());
        let programmes = canonical.parent().ok_or_else(layout)?;
        let docs = programmes.parent().ok_or_else(layout)?;
        let repo_dir = docs.parent().ok_or_else(layout)?;
        if name_of(programmes).as_deref() != Some("programmes")
            || name_of(docs).as_deref() != Some("docs")
        {
            return Err(layout());
        }
        let slug = name_of(&canonical).ok_or_else(layout)?;

        let map_path = canonical.join(MAP_FILE);
        let map_text = std::fs::read_to_string(&map_path).map_err(read_error(&map_path))?;

        let mut files: Vec<PathBuf> = Vec::new();
        for entry in std::fs::read_dir(&canonical).map_err(read_error(&canonical))? {
            let path = entry.map_err(read_error(&canonical))?.path();
            let is_ticket = path.is_file()
                && path.extension().is_some_and(|ext| ext == "md")
                && path.file_name().is_some_and(|name| name != MAP_FILE);
            if is_ticket {
                files.push(path);
            }
        }
        files.sort();
        let mut ticket_texts = Vec::new();
        for path in files {
            let Some(id) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
                continue;
            };
            let text = std::fs::read_to_string(&path).map_err(read_error(&path))?;
            ticket_texts.push((id, text));
        }
        let repo_dir = main_checkout(gate, repo_dir)?;
        Ok(Self::assemble(
            dir.to_path_buf(),
            slug,
            repo_dir,
            &map_text,
            ticket_texts,
        ))
    }

    /// The programme `<repo>/docs/programmes/<slug>` as the commit `rev`
    /// holds it, read through git rather than from the working tree. `repo`
    /// is a main checkout; `dir` is still the working-tree path, for messages.
    pub fn load_at(
        gate: &Gate,
        repo: &Path,
        slug: &str,
        rev: &str,
    ) -> Result<Self, ProgrammeError> {
        let prefix = format!("docs/programmes/{slug}/");
        let names = git_stdout(
            gate,
            repo,
            &["ls-tree", "-z", "--name-only", rev, "--", &prefix],
        )?;
        let mut ids: Vec<String> = names
            .split('\0')
            .filter_map(|path| path.strip_prefix(&prefix))
            .filter(|name| *name != MAP_FILE)
            .filter_map(|name| name.strip_suffix(".md"))
            .filter(|id| !id.is_empty() && !id.contains('/'))
            .map(str::to_string)
            .collect();
        ids.sort();
        // One `cat-file --batch` for the map and every ticket: a git process
        // per file cost seconds on a programme with tens of tickets.
        let mut files = vec![MAP_FILE.to_string()];
        files.extend(ids.iter().map(|id| format!("{id}.md")));
        let input: String = files
            .iter()
            .map(|file| format!("{rev}:{prefix}{file}\n"))
            .collect();
        let printed = git_stdout_with_input(gate, repo, &["cat-file", "--batch"], input)?;
        let texts = batch_contents(&printed);
        if texts.len() != files.len() {
            return Err(ProgrammeError::Git {
                repo: repo.to_path_buf(),
                detail: format!(
                    "cat-file printed {} objects for {} asked",
                    texts.len(),
                    files.len()
                ),
            });
        }
        let mut texts = texts.into_iter();
        let missing = |file: &str| ProgrammeError::Git {
            repo: repo.to_path_buf(),
            detail: format!("{rev}:{prefix}{file} is missing"),
        };
        let map_text = texts.next().flatten().ok_or_else(|| missing(MAP_FILE))?;
        let mut ticket_texts = Vec::new();
        for (id, text) in ids.into_iter().zip(texts) {
            let text = text.ok_or_else(|| missing(&format!("{id}.md")))?;
            ticket_texts.push((id, text));
        }
        // `repo` is already a main checkout: every caller passes one.
        let repo_dir = repo.to_path_buf();
        Ok(Self::assemble(
            repo.join("docs").join("programmes").join(slug),
            slug.to_string(),
            repo_dir,
            &map_text,
            ticket_texts,
        ))
    }

    /// Parses a map and its tickets, given as `(id, text)` sorted by id.
    fn assemble(
        dir: PathBuf,
        slug: String,
        repo_dir: PathBuf,
        map_text: &str,
        ticket_texts: Vec<(String, String)>,
    ) -> Self {
        let (map, mut file_problems) = parse_map(map_text);
        let handoff = has_handoff(map_text);
        let mut tickets = BTreeMap::new();
        let mut unreadable = BTreeSet::new();
        for (id, text) in ticket_texts {
            let (ticket, problems) = parse_ticket(&id, &text);
            file_problems.extend(problems);
            match ticket {
                Some(ticket) => {
                    tickets.insert(id, ticket);
                }
                None => {
                    unreadable.insert(id);
                }
            }
        }
        let root = repo_dir.parent().unwrap_or(&repo_dir).to_path_buf();
        Self {
            dir,
            slug,
            repo_dir,
            root,
            map,
            tickets,
            unreadable,
            handoff,
            file_problems,
            checkouts: OnceLock::new(),
        }
    }

    /// The name of the repository that holds the map: a ticket's repos
    /// when it does not say.
    pub fn default_repo(&self) -> String {
        self.repo_dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// The checkout directories a ticket touches. A written name resolves as
    /// `resolve_names` reads it, and keeps its text when nothing does, so that
    /// the refusals still name it. A directory appears once. The first call
    /// reads the checkouts under `root`; later calls reuse that answer. A git
    /// that could not be run is an error, never the written name.
    pub fn repos_of(&self, gate: &Gate, ticket: &Ticket) -> Result<Vec<String>, ProgrammeError> {
        let Some(written) = &ticket.repos else {
            return Ok(vec![self.default_repo()]);
        };
        let resolved = self.checkouts(gate)?;
        let mut repos: Vec<String> = Vec::new();
        for name in written {
            let dir = resolved
                .dirs
                .get(name)
                .and_then(Option::as_ref)
                .unwrap_or(name);
            if !repos.contains(dir) {
                repos.push(dir.clone());
            }
        }
        Ok(repos)
    }

    /// Each distinct name once. A failure is not kept: a later call reads
    /// again.
    fn checkouts(&self, gate: &Gate) -> Result<&NameResolution, ProgrammeError> {
        if let Some(resolved) = self.checkouts.get() {
            return Ok(resolved);
        }
        let names = self
            .tickets
            .values()
            .flat_map(|t| t.repos.iter().flatten())
            .map(String::as_str)
            .collect();
        let resolved = resolve_names(gate, &self.root, &names)?;
        Ok(self.checkouts.get_or_init(|| resolved))
    }

    /// Every problem, the map's first, then by file and line. A `repos` name
    /// with no checkout of that name is looked up among the checkouts'
    /// origins, which is the one time this runs git.
    pub fn problems(&self, gate: &Gate) -> Result<Vec<Problem>, ProgrammeError> {
        let resolved = self.checkouts(gate)?;
        let existing_repos: BTreeSet<String> = resolved
            .dirs
            .iter()
            .filter(|(_, dir)| dir.is_some())
            .map(|(name, _)| name.clone())
            .collect();
        // A checkout that could not be read is reported whenever some name
        // stays unresolved.
        let unread = if resolved.dirs.values().any(Option::is_none) {
            resolved.unread.clone()
        } else {
            Vec::new()
        };
        let mut problems = self.file_problems.clone();
        problems.extend(analysis::check(
            &self.tickets,
            &self.unreadable,
            &self.map,
            &existing_repos,
        ));
        problems.extend(unread.into_iter().map(|message| Problem {
            file: MAP_FILE.to_string(),
            line: 1,
            message,
        }));
        problems.sort_by(|a, b| {
            (a.file != MAP_FILE, &a.file, a.line).cmp(&(b.file != MAP_FILE, &b.file, b.line))
        });
        Ok(problems)
    }

    /// Where each ticket stands, reading the branches from git and the
    /// claims from `claims` as of `now`. Writes no ref (`merge-tree` writes tree objects): a claim store that cannot
    /// be read marks nothing held and fails nothing, so a listing never goes
    /// blank over it.
    pub fn standings(
        &self,
        gate: &Gate,
        claims: Option<&claim::Store>,
        now: i64,
    ) -> Result<BTreeMap<String, analysis::Standing>, ProgrammeError> {
        // Only an open ticket's standing reads its branch (`analysis::standings`),
        // so the refs of closed and out-of-scope tickets are not judged at all:
        // with hundreds of merged `prog/` refs that judging is most of a load.
        let open: BTreeSet<String> = self
            .tickets
            .values()
            .filter(|ticket| ticket.status == Status::Open)
            .map(|ticket| ticket.id.clone())
            .collect();
        let working = branch_tips(gate, &self.repo_dir, &self.slug, &open)?;
        let holds = claims
            .and_then(|store| {
                let key = self.claim_key(gate).ok()?; // not a repository git can name: nothing was claimed under it
                store.holds(&key, now).ok() // an unreadable claim store marks nothing held
            })
            .unwrap_or_default();
        Ok(analysis::standings(
            &self.tickets,
            &self.slug,
            &working,
            &holds,
        ))
    }

    /// The newest head of each ticket's `prog/<slug>/<id>` branch, for the
    /// tickets in `only` alone: the latest unmerged ref, else the latest
    /// merged one (`merged` set). The refs of other tickets are not judged
    /// (t53: a pass over a map of closed tickets ran `rev-list` on each).
    /// Reads git only, writes no ref.
    pub fn branch_heads(
        &self,
        gate: &Gate,
        only: &BTreeSet<String>,
    ) -> Result<Vec<RefHead>, ProgrammeError> {
        Ok(newest_heads(ref_heads(
            gate,
            &self.repo_dir,
            &self.slug,
            Some(only),
        )?))
    }

    /// The key that names this programme's claims.
    pub fn claim_key(&self, gate: &Gate) -> Result<claim::ClaimKey, ProgrammeError> {
        let common = git_common_dir(gate, &self.repo_dir)?;
        Ok(claim::ClaimKey {
            repo_key: claim::repo_key(&common),
            slug: self.slug.clone(),
        })
    }
}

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
    let is_bare_pair = super::words::word_pair(given)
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
fn git_stdout(gate: &Gate, repo: &Path, args: &[&str]) -> Result<String, ProgrammeError> {
    run_git(gate, repo, || {
        let mut command = greenlift_core::git::git_command(repo);
        command.args(args);
        greenlift_core::procs::run_with_timeout(command, GIT_TIMEOUT, None, None)
    })
}

/// Runs one git process under a permit of `gate` and reads its stdout: a process that could
/// not start for lack of file descriptors is tried once more alone, and
/// then is [`ProgrammeError::OutOfFiles`]. `run` may run twice, so it must
/// only start a git command that reads.
fn run_git(
    gate: &Gate,
    repo: &Path,
    run: impl FnMut() -> Result<ProcessEnd, RunError>,
) -> Result<String, ProgrammeError> {
    let output = run_git_ended(gate, repo, run)?;
    if !output.ended.succeeded() {
        return Err(git_failed(repo, &output));
    }
    Ok(output.stdout)
}

/// [`run_git`] without the judgement of the exit status: the caller reads
/// the [`ProcessEnd`], for a git command whose non-zero exit is an answer.
fn run_git_ended(
    gate: &Gate,
    repo: &Path,
    run: impl FnMut() -> Result<ProcessEnd, RunError>,
) -> Result<ProcessEnd, ProgrammeError> {
    #[cfg(test)]
    if tests::OUT_OF_FILES.with(std::cell::Cell::get) {
        return Err(ProgrammeError::OutOfFiles {
            repo: repo.to_path_buf(),
        });
    }
    gate.run(run, run_out_of_files)
        .map_err(|error| run_failed(repo, &error))
}

/// The error of a git process that did not end with exit 0.
fn git_failed(repo: &Path, output: &ProcessEnd) -> ProgrammeError {
    ProgrammeError::Git {
        repo: repo.to_path_buf(),
        detail: format!("{}: {}", output.ended.describe(), output.stderr.trim()),
    }
}

/// Whether a git run failed for lack of file descriptors, read on the io
/// error before it is turned into text.
fn run_out_of_files(error: &RunError) -> bool {
    match error {
        RunError::Spawn(e) | RunError::Wait(e) | RunError::PromptWrite(e) => {
            super::gitgate::is_out_of_files(e)
        }
        RunError::ReaderPanicked(_) => false,
    }
}

fn run_failed(repo: &Path, error: &RunError) -> ProgrammeError {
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

/// What a ticket's branch says of its plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BranchPlan {
    /// A committed plan under `docs/plans` names the ticket.
    Named,
    /// The branch exists and no plan under `docs/plans` names the ticket.
    Missing,
    /// Neither `prog/<slug>/<id>` nor `origin/prog/<slug>/<id>` exists.
    NoBranch,
}

/// Whether a committed plan on `prog/<slug>/<id>` (local or `origin`) has a
/// `ticket:` line equal to `key`. Committed plans only: an uncommitted one
/// reads as [`BranchPlan::Missing`]. The grep passes `-G --no-line-number
/// --no-column --no-color` so the user's `grep.*` config cannot change its
/// output; exit 1 with no output is "no line", any other end is an error.
pub fn branch_plan(
    gate: &Gate,
    repo: &Path,
    slug: &str,
    id: &str,
    key: &str,
) -> Result<BranchPlan, ProgrammeError> {
    let local = format!("refs/heads/prog/{slug}/{id}");
    let remote = format!("refs/remotes/origin/prog/{slug}/{id}");
    let printed = git_stdout(
        gate,
        repo,
        &["for-each-ref", "--format=%(refname)", &local, &remote],
    )?;
    let refs: Vec<&str> = printed
        .lines()
        .map(str::trim)
        .filter(|name| *name == local || *name == remote)
        .collect();
    if refs.is_empty() {
        return Ok(BranchPlan::NoBranch);
    }
    for name in refs {
        let output = run_git_ended(gate, repo, || {
            let mut command = greenlift_core::git::git_command(repo);
            command.args([
                "grep",
                "-h",
                "-G",
                "--no-line-number",
                "--no-column",
                "--no-color",
                "-e",
                "^ticket:",
                name,
                "--",
                "docs/plans",
            ]);
            greenlift_core::procs::run_with_timeout(command, GIT_TIMEOUT, None, None)
        })?;
        match output.ended {
            Ended::Exited(0) => {}
            Ended::Exited(1) if output.stdout.is_empty() => continue,
            Ended::Exited(_) | Ended::TimedOut | Ended::Cancelled | Ended::Signalled => {
                return Err(git_failed(repo, &output))
            }
        }
        if output.stdout.lines().any(|line| names_ticket(line, key)) {
            return Ok(BranchPlan::Named);
        }
    }
    Ok(BranchPlan::Missing)
}

/// Whether a `ticket:` line, less a trailing ` #` comment and the `\r`,
/// spaces and quotes around the value, is exactly `key`.
fn names_ticket(line: &str, key: &str) -> bool {
    let Some(value) = line.strip_prefix("ticket:") else {
        return false;
    };
    let value = value.split(" #").next().unwrap_or(value);
    value.trim_matches(['\r', ' ', '"', '\'']) == key
}

/// The ids that a local branch or an `origin` remote-tracking branch named
/// `prog/<slug>/<id>` works, each with the latest committer date (Unix
/// seconds) among its refs.
///
/// Each ref and the default branch are read as commit ids once, so a branch
/// that moves during the listing is judged on one tip.
// holds-until: one pass reads the refs once for both listings; until then a
// pass that reads both runs `branch_is_merged` twice per ref (t46).
fn branch_tips(
    gate: &Gate,
    repo: &Path,
    slug: &str,
    open: &BTreeSet<String>,
) -> Result<BTreeMap<String, i64>, ProgrammeError> {
    Ok(ref_heads(gate, repo, slug, Some(open))?
        .into_iter()
        .filter(|head| !head.merged) // its work is on the default branch: it holds nothing
        .fold(BTreeMap::new(), |mut tips, head| {
            let latest = tips.entry(head.ticket).or_insert(head.committed_unix);
            *latest = (*latest).max(head.committed_unix);
            tips
        }))
}

/// The newest head per ticket: an unmerged ref beats a merged one, then the
/// later commit wins.
pub fn newest_heads(heads: Vec<RefHead>) -> Vec<RefHead> {
    let mut best: BTreeMap<String, RefHead> = BTreeMap::new();
    for head in heads {
        let beats =
            |old: &RefHead| (!head.merged, head.committed_unix) > (!old.merged, old.committed_unix);
        if best.get(&head.ticket).is_none_or(beats) {
            best.insert(head.ticket.clone(), head);
        }
    }
    best.into_values().collect()
}

/// One `prog/<slug>/<id>` ref, local or `origin`'s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefHead {
    pub ticket: String,
    /// The tip's commit id.
    pub tip: String,
    /// When the tip was committed, Unix seconds.
    pub committed_unix: i64,
    /// Its work is on the default branch (see `branch_is_merged`).
    pub merged: bool,
}

/// Every `prog/<slug>/<id>` ref, with whether its work is on the default
/// branch, or only those of the tickets in `only` when it is given. A
/// default branch that does not resolve marks none merged.
fn ref_heads(
    gate: &Gate,
    repo: &Path,
    slug: &str,
    only: Option<&BTreeSet<String>>,
) -> Result<Vec<RefHead>, ProgrammeError> {
    let local = format!("refs/heads/prog/{slug}/");
    let remote = format!("refs/remotes/origin/prog/{slug}/");
    let printed = git_stdout(
        gate,
        repo,
        &[
            "for-each-ref",
            "--format=%(refname)\t%(objectname)\t%(committerdate:unix)",
            &local,
            &remote,
        ],
    )?;
    let base = match origin_default(gate, repo)? {
        // a base that does not resolve keeps every branch held
        Some(base) => answered(git_stdout(
            gate,
            repo,
            &["rev-parse", "--verify", "-q", &format!("{base}^{{commit}}")],
        ))?
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty()),
        None => None,
    };
    let mut heads = Vec::new();
    for line in printed.lines() {
        let mut fields = line.splitn(3, '\t');
        let (Some(name), Some(tip), Some(date)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let Some(id) = name
            .strip_prefix(&local)
            .or_else(|| name.strip_prefix(&remote))
        else {
            continue;
        };
        if only.is_some_and(|only| !only.contains(id)) {
            continue;
        }
        let merged = match &base {
            Some(base) => branch_is_merged(gate, repo, base, tip)?,
            None => false,
        };
        let committed = date
            .trim()
            .parse::<i64>()
            .map_err(|e| ProgrammeError::Git {
                repo: repo.to_path_buf(),
                detail: format!("committer date of {name}: {e}"),
            })?;
        heads.push(RefHead {
            ticket: id.to_string(),
            tip: tip.to_string(),
            committed_unix: committed,
            merged,
        });
    }
    Ok(heads)
}

/// Whether the branch whose tip is the commit `tip` is merged into the
/// default branch whose tip is the commit `base`, in one of two cases:
///
/// - it carries commits of its own whose work `base` already holds: merging
///   it into `base` changes nothing, as after a squash or rebase merge
///   (another sha);
/// - it carries no commit of its own and its tip is on `base` but off its
///   first-parent history: it came in as the second parent of a merge commit.
///
/// A tip that is `base`'s tip or on its first-parent history is a fresh
/// claim, cut from the default branch: not merged.
///
/// Offline, in both cases: git alone, no `gh`. A git too old for
/// `merge-tree --write-tree`, a conflict, or any other git failure reads as
/// not merged.
// holds-until: claims or `gh` tell a branch merged by fast-forward (its tip
// is on `base`'s first-parent history) from a fresh claim, and a fresh claim
// cut from a commit that entered `base` as a merge's second parent (same shape
// as a merge-commit merge) from a merged branch; until then the second case
// reads as merged and releases its ticket while the session works (f147).
fn branch_is_merged(
    gate: &Gate,
    repo: &Path,
    base: &str,
    tip: &str,
) -> Result<bool, ProgrammeError> {
    let ahead = answered(git_stdout(
        gate,
        repo,
        &["rev-list", "--count", &format!("{base}..{tip}")],
    ))?;
    let Some(ahead) = ahead.and_then(|n| n.trim().parse::<u64>().ok()) else {
        return Ok(false);
    };
    if ahead == 0 {
        return merged_as_second_parent(gate, repo, base, tip);
    }
    let merged = answered(git_stdout(
        gate,
        repo,
        &["merge-tree", "--write-tree", base, tip],
    ))?;
    let tree = answered(git_stdout(
        gate,
        repo,
        &["rev-parse", &format!("{base}^{{tree}}")],
    ))?;
    Ok(matches!((merged, tree), (Some(m), Some(t))
        if m.lines().next().map(str::trim) == Some(t.trim())))
}

/// Whether `tip`, an ancestor of `base`, lies off `base`'s first-parent
/// history. The first-parent walk from `base` stops at the first commit `tip`
/// reaches, so the first parent of the last commit it prints is `tip` exactly
/// when `tip` is on that history. No commit printed (`tip` is `base`), a git
/// failure, or an unreadable answer reads as not merged.
fn merged_as_second_parent(
    gate: &Gate,
    repo: &Path,
    base: &str,
    tip: &str,
) -> Result<bool, ProgrammeError> {
    let walked = answered(git_stdout(
        gate,
        repo,
        &[
            "log",
            "--first-parent",
            "--format=%P",
            &format!("{tip}..{base}"),
        ],
    ))?;
    let Some(walked) = walked else {
        return Ok(false);
    };
    let Some(parent) = walked
        .lines()
        .next_back() // a root commit prints an empty line: not merged
        .and_then(|line| line.split_whitespace().next())
    else {
        return Ok(false);
    };
    Ok(parent != tip.trim())
}

/// Where a programme is read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// A checkout's files: it has local work on the programme, or the
    /// repository has no `origin` default branch.
    WorkingTree,
    /// A remote-tracking ref, such as `origin/main`.
    Ref(String),
}

impl Source {
    /// `working-tree` or the ref, as `list` and `--json` print it.
    pub fn label(&self) -> &str {
        match self {
            Self::WorkingTree => "working-tree",
            Self::Ref(rev) => rev,
        }
    }
}

/// A programme, and where the resolution rule (SPEC §31) reads it from.
#[derive(Debug)]
pub struct Found {
    /// The main checkout of its repository.
    pub repo: PathBuf,
    /// The checkout whose path names it: the one with local work, else the
    /// main checkout.
    pub checkout: PathBuf,
    pub slug: String,
    pub source: Source,
}

impl Found {
    /// The working-tree path of its directory, which may be absent on disk
    /// when it is read from a ref.
    pub fn dir(&self) -> PathBuf {
        programme_path(&self.checkout, &self.slug)
    }

    pub fn load(&self, gate: &Gate) -> Result<Programme, ProgrammeError> {
        match &self.source {
            Source::WorkingTree => Programme::load(gate, &self.dir()),
            Source::Ref(rev) => Programme::load_at(gate, &self.repo, &self.slug, rev),
        }
    }

    /// The text of its `map.md`, read from the same source as its tickets.
    pub fn map_text(&self, gate: &Gate) -> Result<String, ProgrammeError> {
        match &self.source {
            Source::WorkingTree => {
                let path = self.dir().join(MAP_FILE);
                std::fs::read_to_string(&path).map_err(read_error(&path))
            }
            Source::Ref(rev) => git_stdout(
                gate,
                &self.repo,
                &[
                    "show",
                    &format!("{rev}:{}/{MAP_FILE}", programme_rel(&self.slug)),
                ],
            ),
        }
    }
}

/// The programme's directory as git names it in a pathspec or a
/// `rev:path`, where the separator is always `/`.
fn programme_rel(slug: &str) -> String {
    format!("docs/programmes/{slug}")
}

/// The programme's directory under `base` on disk, joined one component at
/// a time so the path carries the platform's one separator.
fn programme_path(base: &Path, slug: &str) -> PathBuf {
    base.join("docs").join("programmes").join(slug)
}

/// The remote-tracking ref of `origin`'s default branch: what
/// `origin/HEAD` points at, else `origin/main` when it exists.
/// Each candidate must resolve to a commit: an `origin/HEAD` left dangling by
/// a renamed upstream branch is skipped, never read.
/// Git out of file descriptors is an error, never read as "no such ref".
fn origin_default(gate: &Gate, repo: &Path) -> Result<Option<String>, ProgrammeError> {
    let resolves = |rev: &str| {
        answered(git_stdout(
            gate,
            repo,
            &["rev-parse", "--verify", "-q", &format!("{rev}^{{commit}}")],
        )) // exit 1: the ref names no commit
        .map(|printed| printed.is_some())
    };
    // A missing origin/HEAD exits 1; fall back to origin/main.
    let head = answered(git_stdout(
        gate,
        repo,
        &["symbolic-ref", "-q", "--short", "refs/remotes/origin/HEAD"],
    ))?
    .map(|s| s.trim().to_string())
    .filter(|s| !s.is_empty());
    if let Some(head) = head {
        if resolves(&head)? {
            return Ok(Some(head));
        }
    }
    let main = "origin/main".to_string();
    Ok(resolves(&main)?.then_some(main))
}

/// A git call whose failure is an answer (no such ref, an unborn HEAD):
/// `None` on failure, except git out of file descriptors, which is an error.
fn answered(git_answer: Result<String, ProgrammeError>) -> Result<Option<String>, ProgrammeError> {
    match git_answer {
        Ok(printed) => Ok(Some(printed)),
        Err(error) if error.is_out_of_files() => Err(error),
        Err(_) => Ok(None),
    }
}

/// The text of `path` in `repo`'s origin default ref, or why it cannot be
/// read: no repository, no origin ref, no such file.
/// Out of file descriptors reads as one more reason: its only caller is a
/// pause check, where an unreadable ticket keeps the pause.
pub(super) fn read_at_origin(gate: &Gate, repo: &Path, path: &str) -> Result<String, String> {
    if !repo.is_dir() {
        return Err(format!("{} is not a checkout", repo.display()));
    }
    let rev = origin_default(gate, repo)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "it has no origin default ref".to_string())?;
    git_stdout(gate, repo, &["show", &format!("{rev}:{path}")])
        .map_err(|e| format!("{path} cannot be read on {rev}: {e}"))
}

/// A repository's project mode, from `set mode <word>` in `greengate.conf`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectMode {
    Rnd,
    Other(String),
}

/// The mode of `greengate.conf`'s text: the last uncommented `set mode <word>`
/// line decides; a readable file without one is `rnd`; `None` (unreadable)
/// is `maintenance`, so a manifest that cannot be read never weakens a guard.
pub fn project_mode(conf: Option<&str>) -> ProjectMode {
    let Some(text) = conf else {
        return ProjectMode::Other("maintenance".to_string());
    };
    let word = text
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            match (words.next(), words.next(), words.next()) {
                (Some("set"), Some("mode"), Some(word)) => Some(word),
                _ => None,
            }
        })
        .next_back();
    match word {
        None | Some("rnd") => ProjectMode::Rnd,
        Some(other) => ProjectMode::Other(other.to_string()),
    }
}

/// The mode `greengate.conf` declares at `rev` in `repo`; a file git cannot
/// show reads as unreadable, hence `maintenance`.
pub fn read_project_mode(repo: &Path, rev: &str) -> ProjectMode {
    let mut command = greenlift_core::git::git_command(repo);
    command.args(["show", &format!("{rev}:greengate.conf")]);
    let conf = greenlift_core::procs::run_with_timeout(command, GIT_TIMEOUT, None, None)
        .ok()
        .filter(|ended| ended.ended.succeeded())
        .map(|ended| ended.stdout);
    project_mode(conf.as_deref())
}

/// The mode `greengate.conf` declares on `repo`'s `origin/<default>`; a
/// repository with no such ref reads as unreadable, hence `maintenance`.
pub fn origin_project_mode(gate: &Gate, repo: &Path) -> ProjectMode {
    match origin_default(gate, repo) {
        Ok(Some(rev)) => read_project_mode(repo, &rev),
        _ => project_mode(None),
    }
}

/// The slugs of `docs/programmes/*/map.md` in the commit `rev`, sorted.
fn programmes_at(gate: &Gate, repo: &Path, rev: &str) -> Result<BTreeSet<String>, ProgrammeError> {
    let names = git_stdout(
        gate,
        repo,
        &[
            "ls-tree",
            "-r",
            "-z",
            "--name-only",
            rev,
            "--",
            "docs/programmes/",
        ],
    )?;
    let suffix = format!("/{MAP_FILE}");
    Ok(names
        .split('\0')
        .filter_map(|path| path.strip_prefix("docs/programmes/"))
        .filter_map(|rest| rest.strip_suffix(&suffix))
        .filter(|slug| !slug.is_empty() && !slug.contains('/'))
        .map(str::to_string)
        .collect())
}

/// Origin's default ref and the programmes it holds.
struct OriginView {
    rev: String,
    slugs: BTreeSet<String>,
    /// Every tree each `docs/programmes/<slug>` had in the history of `rev`,
    /// by slug (see [`trees_by_slug`]).
    history: BTreeMap<String, BTreeSet<String>>,
}

/// Origin's view of a repository: `None` when it has no default ref, an
/// error when git cannot list the ref it has.
fn origin_view(gate: &Gate, repo: &Path) -> Result<Option<OriginView>, ProgrammeError> {
    let Some(rev) = origin_default(gate, repo)? else {
        return Ok(None);
    };
    let slugs = programmes_at(gate, repo, &rev)?;
    let history = trees_by_slug(gate, repo, &rev)?;
    Ok(Some(OriginView {
        rev,
        slugs,
        history,
    }))
}

/// What `git <args>` prints in `repo`, given `input` on stdin.
fn git_stdout_with_input(
    gate: &Gate,
    repo: &Path,
    args: &[&str],
    input: String,
) -> Result<String, ProgrammeError> {
    let input = input.into_bytes();
    run_git(gate, repo, || {
        let mut command = greenlift_core::git::git_command(repo);
        command.args(args);
        greenlift_core::procs::run_with_timeout(command, GIT_TIMEOUT, Some(input.clone()), None)
    })
}

/// The contents `git cat-file --batch` printed, one per object asked, in
/// order: `None` for an object it reported missing. Each entry is a header
/// `<sha> <type> <size>`, `<size>` bytes, and a newline.
fn batch_contents(printed: &str) -> Vec<Option<String>> {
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

/// Every tree each `docs/programmes/<slug>` had in the history of `rev`, by
/// slug: a checkout whose tree is one of them has nothing origin lacks, even
/// when its commits were squash- or rebase-merged and so are not in `rev`.
///
/// One `git log` for the whole directory: `-t` prints each changed tree,
/// `-m` a merge's change against every parent, `--root` the first commit's,
/// and `--no-renames` keeps one path per entry.
/// A per-slug `rev-list` and `cat-file` gave the same sets, measured on 22
/// programmes in 9 repositories, at two git processes per programme (t27).
fn trees_by_slug(
    gate: &Gate,
    repo: &Path,
    rev: &str,
) -> Result<BTreeMap<String, BTreeSet<String>>, ProgrammeError> {
    let printed = git_stdout(
        gate,
        repo,
        &[
            "log",
            "--full-history",
            "-m",
            "-t",
            "--raw",
            "--root",
            "--no-abbrev",
            "--no-renames",
            "-z",
            "--format=",
            rev,
            "--",
            "docs/programmes/",
        ],
    )?;
    Ok(raw_trees(&printed))
}

/// The trees of `docs/programmes/<slug>` that `git log --raw -t -z` entries
/// name as a change's new side, by slug. Each entry is `:<meta>` then its
/// path, NUL-separated. A deletion (an all-zero sha) names none.
fn raw_trees(printed: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut trees: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut tokens = printed.split('\0');
    while let Some(token) = tokens.next() {
        // A commit's entries may follow a newline left by the empty format.
        let Some(meta) = token.trim_start_matches('\n').strip_prefix(':') else {
            continue;
        };
        let Some(path) = tokens.next() else {
            break;
        };
        // `<old mode> <new mode> <old sha> <new sha> <status>`
        let fields: Vec<&str> = meta.split(' ').collect();
        let (Some(new_mode), Some(new_sha)) = (fields.get(1), fields.get(3)) else {
            continue;
        };
        let Some(slug) = path.strip_prefix("docs/programmes/") else {
            continue;
        };
        let deleted = new_sha.bytes().all(|b| b == b'0');
        if *new_mode == "040000" && !deleted && !slug.is_empty() && !slug.contains('/') {
            trees
                .entry(slug.to_string())
                .or_default()
                .insert((*new_sha).to_string());
        }
    }
    trees
}

/// What origin's default ref says about one programme.
enum Origin<'a> {
    /// The repository has no origin default ref: the files decide.
    Absent,
    /// The ref exists and does not hold the programme.
    Lacks { rev: &'a str },
    /// The ref holds it: every tree its directory had in the ref's history,
    /// and the committer date of the newest commit touching it.
    Holds {
        rev: &'a str,
        trees: BTreeSet<String>,
        changed_at: i64,
    },
}

impl Origin<'_> {
    fn rev(&self) -> Option<&str> {
        match self {
            Self::Absent => None,
            Self::Lacks { rev } | Self::Holds { rev, .. } => Some(rev),
        }
    }
}

fn origin_for<'a>(
    gate: &Gate,
    repo: &Path,
    view: Option<&'a OriginView>,
    slug: &str,
) -> Result<Origin<'a>, ProgrammeError> {
    let Some(view) = view else {
        return Ok(Origin::Absent);
    };
    if !view.slugs.contains(slug) {
        return Ok(Origin::Lacks { rev: &view.rev });
    }
    let printed = git_stdout(
        gate,
        repo,
        &[
            "log",
            "-1",
            "--format=%ct",
            &view.rev,
            "--",
            &programme_rel(slug),
        ],
    )?;
    let changed_at = printed
        .trim()
        .parse::<i64>()
        .map_err(|e| ProgrammeError::Git {
            repo: repo.to_path_buf(),
            detail: format!("last change of {slug} on {}: {e}", view.rev),
        })?;
    Ok(Origin::Holds {
        rev: &view.rev,
        trees: view.history.get(slug).cloned().unwrap_or_default(),
        changed_at,
    })
}

/// Seconds since the epoch of a path's last change, when it has one.
fn mtime_unix(path: &Path) -> Option<i64> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    let secs = modified
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    i64::try_from(secs).ok()
}

/// One file `git status` lists under a programme.
struct Dirty {
    /// Repository-relative.
    path: String,
    deleted: bool,
}

/// What one checkout holds under `docs/programmes/`, read once for all of
/// its programmes.
struct CheckoutState {
    path: PathBuf,
    /// Per slug, the files `git status --porcelain -z -uall` lists under it.
    /// `-uall` names each file of an untracked programme; `-z` keeps odd
    /// names unquoted.
    dirty: BTreeMap<String, Vec<Dirty>>,
    /// Per slug, HEAD's tree for its directory.
    head_trees: BTreeMap<String, String>,
}

/// The slug a repository-relative path under `docs/programmes/<slug>/` is in.
fn slug_of(path: &str) -> Option<&str> {
    let (slug, _) = path.strip_prefix("docs/programmes/")?.split_once('/')?;
    Some(slug).filter(|s| !s.is_empty())
}

fn checkout_state(gate: &Gate, checkout: &Path) -> Result<CheckoutState, ProgrammeError> {
    let printed = git_stdout(
        gate,
        checkout,
        &[
            "status",
            "--porcelain",
            "-z",
            "-uall",
            "--",
            "docs/programmes/",
        ],
    )?;
    let mut dirty: BTreeMap<String, Vec<Dirty>> = BTreeMap::new();
    let mut tokens = printed.split('\0').filter(|t| !t.is_empty());
    while let Some(token) = tokens.next() {
        let (Some(code), Some(path)) = (token.get(..2), token.get(3..)) else {
            continue;
        };
        if code.contains('R') || code.contains('C') {
            tokens.next(); // a rename or copy is followed by its origin path
        }
        if let Some(slug) = slug_of(path) {
            dirty.entry(slug.to_string()).or_default().push(Dirty {
                path: path.to_string(),
                deleted: code.contains('D'),
            });
        }
    }
    // exit 1: an unborn HEAD, which holds nothing committed
    let born = answered(git_stdout(
        gate,
        checkout,
        &["rev-parse", "-q", "--verify", "HEAD"],
    ))?
    .is_some();
    let listed = if born {
        git_stdout(
            gate,
            checkout,
            &["ls-tree", "-z", "HEAD", "docs/programmes/"],
        )?
    } else {
        String::new()
    };
    let head_trees = listed
        .split('\0')
        .filter_map(|entry| {
            let (meta, path) = entry.split_once('\t')?;
            let mut fields = meta.split(' ');
            let (_, kind, sha) = (fields.next()?, fields.next()?, fields.next()?);
            let slug = path.strip_prefix("docs/programmes/")?;
            (kind == "tree" && !slug.is_empty()).then(|| (slug.to_string(), sha.to_string()))
        })
        .collect();
    Ok(CheckoutState {
        path: checkout.to_path_buf(),
        dirty,
        head_trees,
    })
}

/// When a changed file last changed: its own mtime, or for a deleted file
/// the mtime of the nearest directory still on disk, which the deletion
/// touched.
fn changed_at(checkout: &Path, entry: &Dirty) -> Option<i64> {
    let path = checkout.join(&entry.path);
    if !entry.deleted {
        return mtime_unix(&path);
    }
    path.ancestors()
        .skip(1)
        .take_while(|dir| dir.starts_with(checkout))
        .find(|dir| dir.is_dir())
        .and_then(mtime_unix)
}

/// The recency (Unix seconds) of the local work a checkout has on the
/// programme `slug`, or `None` when it has none (SPEC §31).
///
/// Uncommitted changes count, and so does a HEAD whose tree for the
/// directory origin never held. Without origin, a checkout that has the
/// files counts. The recency is the newest change among the listed files
/// and the newest local commit touching the directory.
// holds-until: a person reports a copy chosen or set aside because a
// checkout or a rebase reset its files' mtimes; then a content-based
// recency (the commit or stash that last touched each file) replaces it.
fn local_work(
    gate: &Gate,
    state: &CheckoutState,
    slug: &str,
    origin: &Origin<'_>,
) -> Result<Option<i64>, ProgrammeError> {
    let rel = programme_rel(slug);
    let dirty = state.dirty.get(slug).map_or(&[][..], Vec::as_slice);
    let head_tree = state.head_trees.get(slug);
    let committed = match origin {
        Origin::Absent => state.path.join(&rel).join(MAP_FILE).is_file(),
        Origin::Lacks { .. } => head_tree.is_some(),
        Origin::Holds { trees, .. } => head_tree.is_some_and(|tree| !trees.contains(tree)),
    };
    if dirty.is_empty() && !committed {
        return Ok(None);
    }
    let range = origin
        .rev()
        .map_or_else(|| "HEAD".to_string(), |rev| format!("{rev}..HEAD"));
    let committed_at = if committed {
        git_stdout(
            gate,
            &state.path,
            &["log", "-1", "--format=%ct", &range, "--", &rel],
        )?
        .trim()
        .parse::<i64>()
        .unwrap_or(0) // no commit in the range touches it: the files decide
    } else {
        0
    };
    let files_at = dirty
        .iter()
        .filter_map(|entry| changed_at(&state.path, entry))
        .max()
        .unwrap_or(0);
    Ok(Some(committed_at.max(files_at)))
}

/// The linked worktrees of the repository whose main checkout is `repo`,
/// read from `.git/worktrees/*/gitdir` without running git: each that
/// exists on disk, by path.
fn linked_worktrees(repo: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(repo.join(".git").join("worktrees")) else {
        return Vec::new();
    };
    let mut linked: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| std::fs::read_to_string(entry.path().join("gitdir")).ok())
        .filter_map(|gitdir| Path::new(gitdir.trim()).parent().map(Path::to_path_buf))
        .filter(|path| path.join(".git").is_file())
        .collect();
    linked.sort();
    linked
}

/// The slugs whose `map.md` a checkout's files hold.
fn local_slugs(checkout: &Path) -> BTreeSet<String> {
    let Ok(entries) = std::fs::read_dir(checkout.join("docs").join("programmes")) else {
        return BTreeSet::new();
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.join(MAP_FILE).is_file())
        .filter_map(|path| path.file_name().map(|n| n.to_string_lossy().into_owned()))
        .collect()
}

/// Whether the repository whose main checkout is `repo` can hold a
/// programme: a checkout has `docs/programmes/`, or origin's default ref
/// does, as of the last fetch. One git call at most, so the many
/// repositories without a programme cost little.
// holds-until: a person reports a programme charted upstream, in a
// repository that had none, that `list` missed; then such repositories
// are fetched too, at the cost of a fetch per repository under the root.
pub fn may_hold_programmes(gate: &Gate, repo: &Path) -> bool {
    let on_disk = |checkout: &Path| checkout.join("docs").join("programmes").is_dir();
    if on_disk(repo) || linked_worktrees(repo).iter().any(|c| on_disk(c)) {
        return true;
    }
    let asked =
        "refs/remotes/origin/HEAD:docs/programmes\nrefs/remotes/origin/main:docs/programmes\n";
    match git_stdout_with_input(
        gate,
        repo,
        &["cat-file", "--batch-check"],
        asked.to_string(),
    ) {
        Ok(printed) => printed.lines().any(|line| line.contains(" tree ")),
        // Git out of file descriptors cannot say "none": read the
        // repository, whose own reads then report it.
        Err(error) => error.is_out_of_files(),
    }
}

/// Where one programme is read from, and the local copy it set aside.
struct Choice {
    found: Option<Found>,
    /// The ref read instead of a checkout whose local work was older than
    /// its last change: the person may expect their copy to be read.
    set_aside: Option<String>,
}

/// Where the programme `slug` of `repo` is read from, among the checkout
/// `states` (the main one first), per SPEC §31: the most recent checkout
/// with local work (a tie goes to the earlier one), when that work is no
/// older than origin's last change to the programme (an edit in the same
/// second is the person's); else origin when it holds the programme.
fn choose(
    gate: &Gate,
    repo: &Path,
    slug: &str,
    states: &[CheckoutState],
    view: Option<&OriginView>,
) -> Result<Choice, ProgrammeError> {
    let origin = origin_for(gate, repo, view, slug)?;
    let mut best: Option<(i64, &CheckoutState)> = None;
    for state in states {
        if !programme_path(&state.path, slug).join(MAP_FILE).is_file() {
            continue;
        }
        if let Some(at) = local_work(gate, state, slug, &origin)? {
            if best.is_none_or(|(newest, _)| at > newest) {
                best = Some((at, state));
            }
        }
    }
    let local = |state: &CheckoutState| Found {
        repo: repo.to_path_buf(),
        checkout: state.path.clone(),
        slug: slug.to_string(),
        source: Source::WorkingTree,
    };
    Ok(match (best, origin) {
        (Some((_, state)), Origin::Absent | Origin::Lacks { .. }) => Choice {
            found: Some(local(state)),
            set_aside: None,
        },
        (Some((at, state)), Origin::Holds { changed_at, .. }) if at >= changed_at => Choice {
            found: Some(local(state)),
            set_aside: None,
        },
        (best, Origin::Holds { rev, .. }) => Choice {
            found: Some(Found {
                repo: repo.to_path_buf(),
                checkout: repo.to_path_buf(),
                slug: slug.to_string(),
                source: Source::Ref(rev.to_string()),
            }),
            set_aside: best.map(|_| rev.to_string()),
        },
        (None, Origin::Absent | Origin::Lacks { .. }) => Choice {
            found: None,
            set_aside: None,
        },
    })
}

/// The last path segment of a remote URL, without a trailing `.git`.
fn origin_name(url: &str) -> Option<&str> {
    let url = url.trim().trim_end_matches('/');
    let url = url.strip_suffix(".git").unwrap_or(url);
    url.rsplit(['/', ':']).next().filter(|n| !n.is_empty())
}

/// The `origin` of each main checkout directly under a root, and why any of
/// them could not be read.
struct Origins {
    /// Each checkout's directory and the repository name of its origin.
    found: Vec<(String, String)>,
    /// One message per checkout that could not be read.
    unread: Vec<String>,
}

impl Origins {
    /// The directory of the only checkout whose origin is named `name`: two
    /// claimants resolve nothing.
    fn only_dir(&self, name: &str) -> Option<&str> {
        let mut matching = self.found.iter().filter(|(_, origin)| origin == name);
        match (matching.next(), matching.next()) {
            (Some((dir, _)), None) => Some(dir),
            _ => None,
        }
    }
}

/// Asks git for each checkout's `origin`, so that `include`, `insteadOf` and
/// the case of a key mean what they mean to git. A git that does not run to
/// an exit is an error; one that exits with a failure is kept in `unread`.
fn read_origins(gate: &Gate, root: &Path) -> Result<Origins, ProgrammeError> {
    let mut origins = Origins {
        found: Vec::new(),
        unread: Vec::new(),
    };
    let mut checkouts = Vec::new();
    for entry in std::fs::read_dir(root).map_err(read_error(root))? {
        let path = entry.map_err(read_error(root))?.path();
        match std::fs::metadata(path.join(".git")) {
            Ok(git_dir) if git_dir.is_dir() => checkouts.push(path),
            Ok(_) => {}
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) => {}
            Err(error) => origins.unread.push(format!(
                "could not inspect {}: {error}; a renamed checkout there is not matched",
                path.join(".git").display()
            )),
        }
    }
    checkouts.sort();
    origins.unread.sort();
    // holds-until: 2027-03-01 — reads stay serial (about 5 s for 78 checkouts on a
    // loaded host, only when a name has no directory) until one is timed on an
    // idle host.
    for checkout in checkouts {
        let output = run_git_ended(gate, &checkout, || {
            let mut command = greenlift_core::git::git_command(&checkout);
            // The git dir is named so that a damaged `.git` never answers
            // with the origin of a repository around it.
            command.args(["--git-dir=.git", "remote", "get-url", "origin"]);
            greenlift_core::procs::run_with_timeout(command, GIT_TIMEOUT, None, None)
        })?;
        match output.ended {
            Ended::Exited(0) => {
                let dir = checkout.file_name().and_then(|n| n.to_str());
                match (dir, origin_name(&output.stdout)) {
                    (Some(dir), Some(name)) => {
                        origins.found.push((dir.to_string(), name.to_string()));
                    }
                    (None, Some(_)) => origins.unread.push(format!(
                        "could not name {}: its directory is not UTF-8; a renamed checkout \
                         there is not matched",
                        checkout.display()
                    )),
                    (_, None) => {}
                }
            }
            // No remote of that name.
            Ended::Exited(2) => {}
            Ended::Exited(_) => {
                let why = telling_line(&output.stderr).unwrap_or_else(|| output.ended.describe());
                let git_dir = shell_quote(&checkout.join(".git").display().to_string());
                origins.unread.push(format!(
                    "could not read the origin of {}: {why}; a renamed checkout there is not \
                     matched; to see why, run: git --git-dir={git_dir} remote get-url origin",
                    checkout.display()
                ));
            }
            Ended::TimedOut | Ended::Cancelled | Ended::Signalled => {
                return Err(git_failed(&checkout, &output));
            }
        }
    }
    Ok(origins)
}

/// What written repository names resolve to under a root.
#[derive(Debug)]
struct NameResolution {
    /// Each single-component name and its checkout directory, if it has one.
    dirs: BTreeMap<String, Option<String>>,
    /// Why some checkouts could not be read; empty when no name needed an
    /// origin.
    unread: Vec<String>,
}

/// The one rule for every reader of a written name: the directory of that
/// name when it is a checkout, else the only checkout whose `origin` has that
/// repository name (a renamed checkout directory). A name that is not one
/// path component is never resolved.
fn resolve_names(
    gate: &Gate,
    root: &Path,
    names: &BTreeSet<&str>,
) -> Result<NameResolution, ProgrammeError> {
    let mut dirs = BTreeMap::new();
    let mut origins = None;
    for &name in names {
        let mut components = Path::new(name).components();
        if !matches!(
            (components.next(), components.next()),
            (Some(std::path::Component::Normal(_)), None)
        ) {
            continue;
        }
        let dir = if root.join(name).is_dir() && root.join(name).join(".git").exists() {
            Some(name.to_string())
        } else {
            let read = match origins.take() {
                Some(read) => read,
                None => read_origins(gate, root)?,
            };
            origins.insert(read).only_dir(name).map(str::to_owned)
        };
        dirs.insert(name.to_string(), dir);
    }
    let unread = origins.map(|o| o.unread).unwrap_or_default();
    Ok(NameResolution { dirs, unread })
}

/// The directory `name` means, for a caller that must not guess: a match by
/// origin is refused while any checkout is unread, since that one may claim
/// the name too. The error says why.
pub(super) fn checkout_named(gate: &Gate, root: &Path, name: &str) -> Result<String, String> {
    let names = BTreeSet::from([name]);
    let resolved = resolve_names(gate, root, &names).map_err(|error| error.to_string())?;
    let unread = resolved.unread.first();
    match resolved.dirs.get(name).and_then(Option::as_ref) {
        Some(dir) => match unread {
            Some(why) if dir != name => {
                Err(format!("`{name}` matches `{dir}` by origin, but {why}"))
            }
            _ => Ok(dir.clone()),
        },
        None => {
            let why = unread.map(|why| format!("; {why}")).unwrap_or_default();
            Err(format!(
                "`{name}` is neither a checkout under {} nor the origin of exactly one{why}",
                root.display()
            ))
        }
    }
}

/// The repositories directly under `root`, sorted: main checkouts only (a
/// `.git` directory), since a linked worktree is reached through its main
/// checkout.
pub fn repositories(root: &Path) -> Result<Vec<PathBuf>, ProgrammeError> {
    let mut repos = Vec::new();
    for entry in std::fs::read_dir(root).map_err(read_error(root))? {
        let path = entry.map_err(read_error(root))?.path();
        if path.join(".git").is_dir() {
            repos.push(path);
        }
    }
    repos.sort();
    Ok(repos)
}

/// The repositories directly under `root` that have a `docs/programmes`
/// directory on disk: a filesystem test only, so no git runs for the many
/// that hold none. A child that is a symlink is skipped. A programme that
/// exists only on origin or only in a linked worktree is not found here.
pub fn repositories_with_programmes(root: &Path) -> Result<Vec<PathBuf>, ProgrammeError> {
    Ok(repositories(root)?
        .into_iter()
        .filter(|repo| {
            let is_symlink = std::fs::symlink_metadata(repo)
                .map(|metadata| metadata.file_type().is_symlink())
                .unwrap_or(true);
            !is_symlink && repo.join("docs").join("programmes").is_dir()
        })
        .collect())
}

/// When `found`'s map was handed off, as Unix seconds: the commit time of
/// the last commit that touched it (git keeps no mtimes, so a pull would
/// otherwise win), or the file's mtime for a checkout map with uncommitted
/// changes. `None` when neither can be read.
pub fn map_time(gate: &Gate, found: &Found) -> Option<i64> {
    let map = format!("{}/{MAP_FILE}", programme_rel(&found.slug));
    match &found.source {
        Source::WorkingTree => {
            let dirty = git_stdout(
                gate,
                &found.checkout,
                &["status", "--porcelain", "--", &map],
            )
            .map(|printed| !printed.trim().is_empty())
            .unwrap_or(true);
            let committed = if dirty {
                None
            } else {
                commit_time(
                    gate,
                    &found.checkout,
                    &["log", "-1", "--format=%ct", "--", &map],
                )
            };
            committed.or_else(|| {
                let modified = std::fs::metadata(found.dir().join(MAP_FILE))
                    .and_then(|metadata| metadata.modified())
                    .ok()?;
                let since_epoch = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
                i64::try_from(since_epoch.as_secs()).ok()
            })
        }
        Source::Ref(rev) => commit_time(
            gate,
            &found.repo,
            &["log", "-1", "--format=%ct", rev.as_str(), "--", &map],
        ),
    }
}

fn commit_time(gate: &Gate, dir: &Path, args: &[&str]) -> Option<i64> {
    git_stdout(gate, dir, args).ok()?.trim().parse().ok()
}

/// The programmes of one repository, and what was skipped on the way: each
/// note is a line for stderr, never a failure.
pub struct Listed {
    pub found: Vec<Found>,
    pub notes: Vec<String>,
    /// The main-checkout directory of each programme whose source could not
    /// be selected (its `choose` failed), in slug order. Each also has a
    /// line in `notes` saying why; the other programmes are still listed.
    pub unreadable: Vec<PathBuf>,
    /// The checkouts and programme directories skipped because git ran out
    /// of file descriptors, even alone. They have no line in `notes`: the
    /// caller says it once for every repository (`gitgate::skipped_summary`).
    pub out_of_files: Vec<PathBuf>,
}

/// Origin's view of a repository, and a note when git could not list its
/// ref: the files are read instead, so one repository never hides the
/// others. Git out of file descriptors is an error, never a reason to read the
/// files instead.
fn origin_view_noted(
    gate: &Gate,
    repo: &Path,
) -> Result<(Option<OriginView>, Option<String>), ProgrammeError> {
    match origin_view(gate, repo) {
        Ok(view) => Ok((view, None)),
        Err(error) if error.is_out_of_files() => Err(error),
        Err(error) => Ok((
            None,
            Some(format!(
                "{}: {error}; reading the files instead",
                repo.display()
            )),
        )),
    }
}

/// The programmes of the repository whose main checkout is `repo`, by slug,
/// once each. The candidates are origin's default branch and every
/// checkout, linked worktrees included (SPEC §31).
pub fn programmes_of(gate: &Gate, repo: &Path) -> Result<Listed, ProgrammeError> {
    let mut notes = Vec::new();
    if !may_hold_programmes(gate, repo) {
        return Ok(Listed {
            found: Vec::new(),
            notes,
            unreadable: Vec::new(),
            out_of_files: Vec::new(),
        });
    }
    // Every step below spawns git processes (tens of ms each), and the
    // session-start hook reads this under a deadline: the independent ones
    // run on scoped threads, and their results are taken in input order, so
    // the outcome is the same as a sequential read. The git processes those
    // threads start are bounded by the git gate (`super::gitgate`), sized
    // from the open-file limit, not by the thread count.
    let linked = linked_worktrees(repo);
    let (view_noted, main_state, linked_states) = std::thread::scope(|scope| {
        let view = super::spawn_worker(scope, || origin_view_noted(gate, repo));
        let main_state = super::spawn_worker(scope, || checkout_state(gate, repo));
        let linked_states: Vec<_> = linked
            .iter()
            .map(|path| super::spawn_worker(scope, move || checkout_state(gate, path)))
            .collect();
        (
            join_scoped(view),
            join_scoped(main_state),
            linked_states
                .into_iter()
                .map(join_scoped)
                .collect::<Vec<_>>(),
        )
    });
    let (view, note) = view_noted?;
    notes.extend(note);
    let mut states = vec![main_state?];
    let mut out_of_files = Vec::new();
    for (path, state) in linked.iter().zip(linked_states) {
        match state {
            Ok(state) => states.push(state),
            Err(error) if error.is_out_of_files() => out_of_files.push(path.clone()),
            Err(error) => notes.push(format!("{}: {error}; skipped", path.display())),
        }
    }
    let mut slugs: BTreeSet<String> = states.iter().flat_map(|s| local_slugs(&s.path)).collect();
    if let Some(view) = &view {
        slugs.extend(view.slugs.iter().cloned());
    }
    let chosen: Vec<_> = std::thread::scope(|scope| {
        let handles: Vec<_> = slugs
            .iter()
            .map(|slug| {
                let (states, view) = (&states, view.as_ref());
                super::spawn_worker(scope, move || choose(gate, repo, slug, states, view))
            })
            .collect();
        handles.into_iter().map(join_scoped).collect()
    });
    let settled = settle(repo, slugs.iter(), chosen);
    notes.extend(settled.notes);
    out_of_files.extend(settled.out_of_files);
    Ok(Listed {
        found: settled.found,
        notes,
        unreadable: settled.unreadable,
        out_of_files,
    })
}

/// What each slug's selection came to: the programmes chosen, and for each
/// slug whose selection failed its directory and a note saying why, or, when
/// git ran out of file descriptors, its directory in `out_of_files` instead
/// of a note. A copy set aside is a stale branch among many: `list` is quiet
/// about it; `frontier`, `show` and `check` on its directory say it.
fn settle<'a>(
    repo: &Path,
    slugs: impl Iterator<Item = &'a String>,
    chosen: Vec<Result<Choice, ProgrammeError>>,
) -> Settled {
    let mut settled = Settled::default();
    for (slug, choice) in slugs.zip(chosen) {
        match choice {
            Ok(choice) => settled.found.extend(choice.found),
            Err(error) => {
                let dir = programme_path(repo, slug);
                if error.is_out_of_files() {
                    settled.out_of_files.push(dir.clone());
                } else {
                    settled
                        .notes
                        .push(format!("{}: {error}; skipped", dir.display()));
                }
                settled.unreadable.push(dir);
            }
        }
    }
    settled
}

/// What [`settle`] came to.
#[derive(Default)]
struct Settled {
    found: Vec<Found>,
    unreadable: Vec<PathBuf>,
    notes: Vec<String>,
    out_of_files: Vec<PathBuf>,
}

/// The value of a scoped thread; a panic in it is re-raised here, as it
/// would have been had the work run on this thread.
fn join_scoped<T>(handle: std::thread::ScopedJoinHandle<'_, T>) -> T {
    handle
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

/// A programme directory as a command named it: the checkout that holds
/// it, its repository's main checkout and its slug. The directory itself
/// may be absent (a programme only origin holds).
#[derive(Debug)]
pub struct Located {
    pub checkout: PathBuf,
    pub repo: PathBuf,
    pub slug: String,
    /// The directory as named, absolute.
    pub dir: PathBuf,
}

/// Reads `<checkout>/docs/programmes/<slug>` off the shape of `dir`, made
/// absolute without resolving it, so a directory absent on disk is still
/// named.
pub fn locate(gate: &Gate, dir: &Path) -> Result<Located, ProgrammeError> {
    let absolute = std::path::absolute(dir).map_err(read_error(dir))?;
    let layout = || ProgrammeError::Layout {
        dir: dir.to_path_buf(),
    };
    let name_of = |path: &Path| path.file_name().map(|n| n.to_string_lossy().into_owned());
    let slug = name_of(&absolute).ok_or_else(layout)?;
    let programmes = absolute.parent().ok_or_else(layout)?;
    let docs = programmes.parent().ok_or_else(layout)?;
    if name_of(programmes).as_deref() != Some("programmes")
        || name_of(docs).as_deref() != Some("docs")
    {
        return Err(layout());
    }
    let named_checkout = docs.parent().ok_or_else(layout)?;
    let checkout = named_checkout
        .canonicalize()
        .map_err(read_error(named_checkout))?;
    let repo = main_checkout(gate, &checkout)?;
    Ok(Located {
        checkout,
        repo,
        slug,
        dir: absolute,
    })
}

/// A located programme and where it is read from, with lines for stderr.
pub struct Resolved {
    pub found: Found,
    pub notes: Vec<String>,
}

/// Where `frontier`, `show` and `check` read a located programme from
/// (SPEC §31): its checkout's files when they hold local work no older than
/// origin's last change, else origin's default branch when it holds the
/// programme, else the files. Local work set aside is named in a note, so
/// a `check` that passes on origin never hides the edits it did not read.
pub fn resolve(gate: &Gate, located: &Located) -> Result<Resolved, ProgrammeError> {
    let (view, note) = origin_view_noted(gate, &located.repo)?;
    let mut notes: Vec<String> = note.into_iter().collect();
    let state = checkout_state(gate, &located.checkout)?;
    let choice = choose(
        gate,
        &located.repo,
        &located.slug,
        std::slice::from_ref(&state),
        view.as_ref(),
    )?;
    if let Some(rev) = &choice.set_aside {
        notes.push(format!(
            "{}: local work older than {rev}'s last change; reading {rev} (commit or edit the files to read yours)",
            located.dir.display()
        ));
    }
    let files = programme_path(&located.checkout, &located.slug).join(MAP_FILE);
    let found = match choice.found {
        Some(found) => Found {
            checkout: located.checkout.clone(),
            ..found
        },
        None if files.is_file() => Found {
            repo: located.repo.clone(),
            checkout: located.checkout.clone(),
            slug: located.slug.clone(),
            source: Source::WorkingTree,
        },
        None => {
            return Err(ProgrammeError::Read {
                path: located.dir.join(MAP_FILE),
                cause: std::io::Error::from(std::io::ErrorKind::NotFound),
            })
        }
    };
    Ok(Resolved { found, notes })
}

/// How long a fetch runs before relais asks it to stop; git's own ssh and
/// HTTP limits (5 s) normally end it first.
pub const FETCH_BACKSTOP: Duration = Duration::from_secs(10);
/// How long a fetch asked to stop has before it is killed.
const FETCH_GRACE: Duration = Duration::from_secs(2);

/// Why a fetch did not refresh origin's refs.
#[derive(Debug)]
pub enum FetchFailureKind {
    /// It was still running at the backstop.
    TimedOut(Duration),
    /// git ended with a failure; its most telling stderr line.
    Git(String),
    /// git could not be started or waited for.
    Process(std::io::Error),
}

impl std::fmt::Display for FetchFailureKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TimedOut(after) => write!(f, "timed out after {} s", after.as_secs()),
            Self::Git(line) => f.write_str(line),
            Self::Process(error) => write!(f, "git: {error}"),
        }
    }
}

/// A fetch that failed, and the lock files it left that were not there
/// before it ran.
#[derive(Debug)]
pub struct FetchFailure {
    pub kind: FetchFailureKind,
    pub locks: Vec<PathBuf>,
}

impl std::fmt::Display for FetchFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.kind)?;
        if !self.locks.is_empty() {
            let named: Vec<String> = self.locks.iter().map(|l| l.display().to_string()).collect();
            write!(
                f,
                "; lock left: {} (remove it if no git is running)",
                named.join(", ")
            )?;
        }
        Ok(())
    }
}

impl FetchFailure {
    /// Whether git could not start for lack of file descriptors, even on
    /// its retry alone.
    pub fn is_out_of_files(&self) -> bool {
        matches!(&self.kind, FetchFailureKind::Process(error) if super::gitgate::is_out_of_files(error))
    }
}

impl std::error::Error for FetchFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.kind {
            FetchFailureKind::Process(error) => Some(error),
            FetchFailureKind::TimedOut(_) | FetchFailureKind::Git(_) => None,
        }
    }
}

/// Whether the repository names an `origin` remote.
pub fn has_origin(gate: &Gate, repo: &Path) -> bool {
    git_stdout(gate, repo, &["remote", "get-url", "origin"]).is_ok() // exit 2: no such remote
}

/// The line of git's stderr that says why: the first `fatal:` or `error:`
/// line, else the first non-empty one (a `warning:` often comes first).
fn telling_line(stderr: &str) -> Option<String> {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    lines
        .iter()
        .find(|l| l.starts_with("fatal:") || l.starts_with("error:"))
        .or_else(|| lines.first())
        .map(ToString::to_string)
}

/// `git fetch --prune -q origin` in `repo`, bounded by `backstop`
/// (SPEC §31; callers pass [`FETCH_BACKSTOP`]).
///
/// The child stays in relais's own process group, so a terminal Ctrl-C
/// reaches git and its ssh, and git removes its own lock files; the
/// backstop asks it to stop with SIGTERM, which git also cleans up after,
/// and kills it when it did not stop within the grace period. A parent
/// that signals relais's pid alone (a `timeout(1)`, a hook's limit) ends
/// relais and its backstop: git then runs on, bounded only by the ssh and
/// HTTP limits set here (about 5 s), and not at all over a local or `ext::`
/// transport.
///
/// The fetch runs under a permit of the git gate (`super::gitgate`), held
/// for the fetch process alone: [`lock_files`] runs git under its own
/// permit, so it is never called while the fetch holds one.
pub fn fetch_origin(gate: &Gate, repo: &Path, backstop: Duration) -> Result<(), FetchFailure> {
    let locks_before = lock_files(gate, repo);
    gate.run(
        || fetch_process(repo, backstop),
        |kind| matches!(kind, FetchFailureKind::Process(e) if super::gitgate::is_out_of_files(e)),
    )
    .map_err(|kind| {
        let mut locks = lock_files(gate, repo);
        locks.retain(|lock| !locks_before.contains(lock));
        FetchFailure { kind, locks }
    })
}

/// One `git fetch` process of [`fetch_origin`], spawned, watched and reaped.
fn fetch_process(repo: &Path, backstop: Duration) -> Result<(), FetchFailureKind> {
    use std::io::Read;
    let mut command = greenlift_core::git::git_command(repo);
    command
        .args([
            "-c",
            "credential.interactive=never",
            "fetch",
            "--prune",
            "-q",
            "origin",
        ])
        .env("GIT_TERMINAL_PROMPT", "0")
        .env(
            "GIT_SSH_COMMAND",
            "ssh -o BatchMode=yes -o ConnectTimeout=5 -o ServerAliveInterval=5 -o ServerAliveCountMax=1",
        )
        .env("GIT_HTTP_LOW_SPEED_LIMIT", "1000")
        .env("GIT_HTTP_LOW_SPEED_TIME", "5")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    let mut child = command.spawn().map_err(FetchFailureKind::Process)?;
    let stderr = child.stderr.take();
    // Drained on its own thread so a chatty git never blocks on the pipe;
    // an ssh orphaned by the kill may hold it open, so it is joined only
    // when git ended on its own, and otherwise ends with that ssh.
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut pipe) = stderr {
            drop(pipe.read_to_string(&mut text)); // a partial read still names the failure
        }
        text
    });
    let started = std::time::Instant::now();
    let mut asked: Option<std::time::Instant> = None;
    let mut killed = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(e) => {
                drop(child.kill()); // already gone: the wait below returns at once
                drop(child.wait()); // reaped so no zombie outlives the error
                return Err(FetchFailureKind::Process(e));
            }
        }
        match asked {
            None if started.elapsed() >= backstop => {
                drop(greenlift_core::procs::terminate(child.id())); // already gone: the next try_wait says so
                asked = Some(std::time::Instant::now());
            }
            Some(at) if !killed && at.elapsed() >= FETCH_GRACE => {
                drop(child.kill()); // already reaped: the next try_wait says so
                killed = true;
            }
            _ => {}
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    if asked.is_some() {
        return Err(FetchFailureKind::TimedOut(backstop));
    }
    if status.success() {
        return Ok(());
    }
    let text = reader.join().unwrap_or_default();
    Err(FetchFailureKind::Git(
        telling_line(&text).unwrap_or_else(|| "git fetch failed".to_string()),
    ))
}

/// The `*.lock` files under the repository's common git directory: its
/// top level and `refs/`, where a fetch takes its locks.
fn lock_files(gate: &Gate, repo: &Path) -> Vec<PathBuf> {
    let Ok(printed) = git_stdout(
        gate,
        repo,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    ) else {
        return Vec::new();
    };
    let common = PathBuf::from(printed.trim());
    let mut locks = Vec::new();
    let mut pending = vec![(common.clone(), false), (common.join("refs"), true)];
    while let Some((dir, recurse)) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for path in entries.filter_map(Result::ok).map(|e| e.path()) {
            if path.is_dir() {
                if recurse {
                    pending.push((path, true));
                }
            } else if path.extension().is_some_and(|ext| ext == "lock") {
                locks.push(path);
            }
        }
    }
    locks.sort();
    locks
}

/// Whether a map has a `## Handoff` heading outside a fenced code block.
pub fn has_handoff(map_text: &str) -> bool {
    let lines: Vec<&str> = map_text.lines().collect();
    prose_lines(&lines, 0)
        .into_iter()
        .any(|(_, line)| line.trim_end() == "## Handoff")
}

#[cfg(test)]
mod tests {
    #[test]
    fn project_mode_reads_the_last_uncommented_set_mode_line() {
        use super::{project_mode, ProjectMode};
        assert_eq!(project_mode(Some("set foo bar\n")), ProjectMode::Rnd);
        assert_eq!(project_mode(Some("set mode rnd\n")), ProjectMode::Rnd);
        assert_eq!(
            project_mode(Some("set mode maintenance\n")),
            ProjectMode::Other("maintenance".into())
        );
        assert_eq!(
            project_mode(Some("set mode maintenance\n# set mode rnd\n")),
            ProjectMode::Other("maintenance".into())
        );
        assert_eq!(
            project_mode(Some("set mode rnd\nset mode maintenance\n")),
            ProjectMode::Other("maintenance".into())
        );
        assert_eq!(project_mode(None), ProjectMode::Other("maintenance".into()));
    }

    use super::*;

    #[test]
    fn a_bare_pair_resolves_to_the_one_stem_it_starts_and_a_full_stem_is_kept() {
        let stems = ["amber-otter-fix-it", "bold-fox-x", "f1-old"];
        assert_eq!(
            resolve_ticket("amber-otter", stems),
            Ok("amber-otter-fix-it".to_string())
        );
        assert_eq!(
            resolve_ticket("amber-otter-fix-it", stems),
            Ok("amber-otter-fix-it".to_string())
        );
        assert_eq!(resolve_ticket("f1-old", stems), Ok("f1-old".to_string()));
        assert_eq!(resolve_ticket("t9", stems), Ok("t9".to_string()));
        assert_eq!(
            resolve_ticket("bold-otter", stems),
            Err(Unresolved::NoMatch)
        );
    }

    #[test]
    fn a_pair_that_starts_several_stems_lists_them_sorted() {
        assert_eq!(
            resolve_ticket(
                "amber-otter",
                ["amber-otter-b", "amber-otter", "amber-otter-a"]
            ),
            Err(Unresolved::Ambiguous(vec![
                "amber-otter".to_string(),
                "amber-otter-a".to_string(),
                "amber-otter-b".to_string(),
            ]))
        );
        assert_eq!(
            resolve_ticket("amber-otter", ["amber-otterly-x"]),
            Err(Unresolved::NoMatch)
        );
    }

    fn ref_head(ticket: &str, tip: &str, committed_unix: i64, merged: bool) -> RefHead {
        RefHead {
            ticket: ticket.into(),
            tip: tip.into(),
            committed_unix,
            merged,
        }
    }

    #[test]
    fn the_newest_head_prefers_unmerged_then_the_later_commit() {
        let heads = newest_heads(vec![
            ref_head("t1", "merged-new", 300, true),
            ref_head("t1", "open-old", 100, false),
            ref_head("t1", "open-newer", 200, false),
            ref_head("t2", "merged-a", 100, true),
            ref_head("t2", "merged-b", 200, true),
        ]);
        let tips: Vec<(&str, &str)> = heads
            .iter()
            .map(|head| (head.ticket.as_str(), head.tip.as_str()))
            .collect();
        assert_eq!(tips, [("t1", "open-newer"), ("t2", "merged-b")]);
    }

    /// A repository whose `origin/main` holds `base`, with `merged` (a
    /// branch whose work `origin/main` has) and `open` (one commit ahead).
    fn repo_with_prog_branches(name: &str) -> greenlift_core::test_support::TempDir {
        let repo = committed_repo(name);
        // The message differs from the content, so two commits of one file
        // never share a sha, whatever the second.
        let add = |file: &str, message: &str| {
            std::fs::write(repo.join(file), file).expect("file");
            git(&repo, &["add", "-A"]);
            git(&repo, &["commit", "-q", "-m", message]);
        };
        // `done` holds a.txt on its own commit, which `origin/main` also holds
        // under another sha (a squash merge); `work` is a commit ahead.
        git(&repo, &["checkout", "-q", "-b", "prog/p/done"]);
        add("a.txt", "done: a");
        git(
            &repo,
            &["checkout", "-q", "-b", "squashed", "prog/p/done~1"],
        );
        add("a.txt", "squashed: a");
        git(
            &repo,
            &["update-ref", "refs/remotes/origin/main", "squashed"],
        );
        git(&repo, &["checkout", "-q", "-b", "prog/p/work", "squashed"]);
        add("b.txt", "work: b");
        repo
    }

    fn tickets_of(heads: &[RefHead]) -> Vec<(&str, bool)> {
        let mut seen: Vec<_> = heads
            .iter()
            .map(|head| (head.ticket.as_str(), head.merged))
            .collect();
        seen.sort_unstable();
        seen
    }

    #[test]
    fn ref_heads_judge_only_the_tickets_asked_for() {
        let repo = repo_with_prog_branches("load-ref-heads-only");
        let gate = Gate::new(4);
        let all = ref_heads(&gate, &repo, "p", None).expect("all");
        assert_eq!(tickets_of(&all), [("done", true), ("work", false)]);
        let open: BTreeSet<String> = ["work".to_string()].into();
        let only = ref_heads(&gate, &repo, "p", Some(&open)).expect("open");
        assert_eq!(tickets_of(&only), [("work", false)]);
        // An open ticket whose branch is merged is still listed, as merged.
        let merged_open: BTreeSet<String> = ["done".to_string()].into();
        let merged = ref_heads(&gate, &repo, "p", Some(&merged_open)).expect("merged");
        assert_eq!(tickets_of(&merged), [("done", true)]);
    }

    /// The pass's own read (t53): `branch_heads` judges the ids it is given
    /// and no others. Fails if it passes every ref again.
    #[test]
    fn branch_heads_list_only_the_given_tickets() {
        let repo = repo_with_prog_branches("load-branch-heads-only");
        let programme = Programme {
            dir: repo.join("docs/programmes/p"),
            slug: "p".into(),
            repo_dir: repo.to_path_buf(),
            root: repo.to_path_buf(),
            map: MapDoc::default(),
            tickets: BTreeMap::new(),
            unreadable: BTreeSet::new(),
            handoff: false,
            file_problems: Vec::new(),
            checkouts: OnceLock::new(),
        };
        let gate = Gate::new(4);
        let open: BTreeSet<String> = ["work".to_string()].into();
        let heads = programme.branch_heads(&gate, &open).expect("heads");
        assert_eq!(tickets_of(&heads), [("work", false)]);
        let none = programme
            .branch_heads(&gate, &BTreeSet::new())
            .expect("none");
        assert!(none.is_empty(), "{none:?}");
    }

    #[test]
    fn a_handoff_heading_inside_a_fence_is_not_one() {
        assert!(has_handoff("# M\n\n## Handoff\n\ntext\n"));
        assert!(!has_handoff("# M\n\n```\n## Handoff\n```\n"));
        assert!(!has_handoff("# M\n\n~~~md\n## Handoff\n~~~\n"));
        assert!(has_handoff("```\nx\n```\n## Handoff\n"));
        assert!(!has_handoff("## Handoffs\n### Handoff\n"));
    }

    std::thread_local! {
        /// Set on a thread, every git call on it fails as out of file
        /// descriptors, without starting git.
        pub(super) static OUT_OF_FILES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// `work` with every git call on this thread out of file descriptors.
    fn out_of_files<T>(work: impl FnOnce() -> T) -> T {
        OUT_OF_FILES.with(|on| on.set(true));
        let done = work();
        OUT_OF_FILES.with(|on| on.set(false));
        done
    }

    /// A repository with one commit and no origin.
    fn committed_repo(name: &str) -> greenlift_core::test_support::TempDir {
        let scratch = greenlift_core::test_support::short_temp_dir(name);
        git(&scratch, &["init", "-q"]);
        git(&scratch, &["commit", "-q", "--allow-empty", "-m", "init"]);
        scratch
    }

    /// A repository at `root/name` whose origin is `url`, or with none.
    fn checkout_at(root: &Path, name: &str, url: Option<&str>) -> PathBuf {
        let checkout = root.join(name);
        std::fs::create_dir_all(&checkout).expect("dir");
        git(&checkout, &["init", "-q"]);
        if let Some(url) = url {
            git(&checkout, &["remote", "add", "origin", url]);
        }
        checkout
    }

    /// Appends `text` to the config of the checkout.
    fn append_config(checkout: &Path, text: &str) {
        let config = checkout.join(".git/config");
        let was = std::fs::read_to_string(&config).expect("config");
        std::fs::write(config, format!("{was}{text}")).expect("config");
    }

    fn origins_of(root: &Path) -> Origins {
        read_origins(&Gate::new(2), root).expect("origins")
    }

    fn named(root: &Path, name: &str) -> Option<String> {
        checkout_named(&Gate::new(2), root, name).ok()
    }

    #[test]
    fn a_renamed_checkout_answers_to_the_name_of_its_origin() {
        let root = greenlift_core::test_support::short_temp_dir("renamed-origin");
        let checkout = root.join("new-name");
        std::fs::create_dir(&checkout).expect("dir");
        git(&checkout, &["init", "-q"]);
        git(
            &checkout,
            &["remote", "add", "origin", "git@host:owner/old-name.git"],
        );
        assert_eq!(named(&root, "old-name").as_deref(), Some("new-name"));
        assert_eq!(named(&root, "new-name").as_deref(), Some("new-name"));
        assert_eq!(named(&root, "a/new-name"), None);
        assert_eq!(named(&root, "other"), None);
        let twin = root.join("twin");
        std::fs::create_dir(&twin).expect("dir");
        git(&twin, &["init", "-q"]);
        git(
            &twin,
            &["remote", "add", "origin", "https://host/owner/old-name"],
        );
        assert_eq!(
            named(&root, "old-name"),
            None,
            "two checkouts claim the name: ambiguous, so unresolved"
        );
        let exact = root.join("old-name");
        std::fs::create_dir(&exact).expect("dir");
        git(&exact, &["init", "-q"]);
        assert_eq!(
            named(&root, "old-name").as_deref(),
            Some("old-name"),
            "the directory of that name wins over any origin"
        );
        assert_eq!(origin_name("https://h/o/x.git/"), Some("x"));
    }

    #[test]
    fn the_origin_is_the_one_git_reports() {
        let root = greenlift_core::test_support::short_temp_dir("origin-as-git");
        let included = checkout_at(&root, "included", None);
        std::fs::write(
            included.join(".git/extra"),
            "[remote \"origin\"]\n\turl = git@host:owner/from-include.git\n",
        )
        .expect("extra");
        append_config(&included, "[include]\n\tpath = extra\n");
        let rewritten = checkout_at(&root, "rewritten", Some("short"));
        append_config(
            &rewritten,
            "[url \"https://host/owner/from-instead-of.git\"]\n\tinsteadOf = short\n",
        );
        let upper = checkout_at(&root, "upper", None);
        append_config(
            &upper,
            "[remote \"origin\"]\n\tURL = git@host:owner/from-upper.git\n",
        );
        let origins = origins_of(&root);
        for name in ["from-include", "from-instead-of", "from-upper"] {
            assert!(
                origins.only_dir(name).is_some(),
                "{name}: {:?}",
                origins.found
            );
        }
        assert!(origins.unread.is_empty(), "{:?}", origins.unread);
    }

    #[test]
    fn a_broken_checkout_is_named_and_a_match_beside_it_stands() {
        let root = greenlift_core::test_support::short_temp_dir("origin-broken");
        checkout_at(&root, "good", Some("git@host:owner/old-name.git"));
        let broken = checkout_at(&root, "broken", None);
        append_config(&broken, "[oops\n");
        let origins = origins_of(&root);
        assert!(origins.only_dir("old-name").is_some());
        assert_eq!(origins.unread.len(), 1, "{:?}", origins.unread);
        let expected = format!(
            "could not read the origin of {}: fatal: bad config line ",
            broken.display()
        );
        assert!(
            origins.unread[0].starts_with(&expected),
            "{:?}",
            origins.unread
        );
    }

    /// A `.git` that cannot be stat'ed is a checkout not read, not none.
    #[cfg(unix)]
    #[test]
    fn a_git_dir_that_cannot_be_inspected_is_named() {
        let root = greenlift_core::test_support::short_temp_dir("origin-inspect");
        let looped = root.join("looped");
        std::fs::create_dir_all(&looped).expect("dir");
        std::os::unix::fs::symlink(".git", looped.join(".git")).expect("symlink");
        let origins = origins_of(&root);
        assert_eq!(origins.unread.len(), 1, "{:?}", origins.unread);
        let expected = format!("could not inspect {}: ", looped.join(".git").display());
        assert!(
            origins.unread[0].starts_with(&expected),
            "{:?}",
            origins.unread
        );
    }

    /// Without the named git dir, git would walk up and answer with the
    /// surrounding repository's origin.
    #[test]
    fn a_damaged_git_dir_never_borrows_the_origin_around_it() {
        let outer = greenlift_core::test_support::short_temp_dir("origin-walk");
        git(&outer, &["init", "-q"]);
        git(
            &outer,
            &["remote", "add", "origin", "git@host:owner/old-name.git"],
        );
        std::fs::create_dir_all(outer.join("root/damaged/.git")).expect("dirs");
        let origins = origins_of(&outer.join("root"));
        assert!(origins.only_dir("old-name").is_none());
        assert_eq!(origins.unread.len(), 1, "{:?}", origins.unread);
    }

    #[test]
    fn problems_look_up_origins_only_for_a_name_without_a_checkout() {
        let root = greenlift_core::test_support::short_temp_dir("origin-problems");
        // An ordinary directory holds the old name: the origin still answers.
        std::fs::create_dir_all(root.join("old-name")).expect("dir");
        checkout_at(&root, "new-name", Some("git@host:owner/old-name.git"));
        let broken = checkout_at(&root, "broken", None);
        append_config(&broken, "[oops\n");
        let programme = |repo: &str| {
            let text = format!(
                "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"open\"\nblocked_by = []\n\
                 repos = [\"{repo}\"]\n+++\n# T\n\n## Question\n\nq\n"
            );
            let ticket = parse_ticket("t01", &text).0.expect("ticket");
            Programme {
                dir: root.join("alpha/docs/programmes/p"),
                slug: "p".into(),
                repo_dir: root.join("alpha"),
                root: root.to_path_buf(),
                map: MapDoc::default(),
                tickets: BTreeMap::from([("t01".to_string(), ticket)]),
                unreadable: BTreeSet::new(),
                handoff: false,
                file_problems: Vec::new(),
                checkouts: OnceLock::new(),
            }
        };
        let gate = Gate::new(2);
        let lines = |repo: &str| {
            programme(repo)
                .problems(&gate)
                .expect("problems")
                .into_iter()
                .map(|p| p.message)
                .collect::<Vec<_>>()
        };
        // A name with its own checkout starts no git at all.
        assert!(out_of_files(|| programme("new-name").problems(&gate)).is_ok());
        let found = lines("old-name");
        assert!(
            !found.iter().any(|m| m.contains("origin")),
            "resolved, so the broken checkout is not reported: {found:?}"
        );
        let found = lines("ghost");
        assert!(
            found
                .iter()
                .any(|m| m.starts_with("could not read the origin of")),
            "{found:?}"
        );
        let ghost = programme("ghost");
        let failed = out_of_files(|| ghost.repos_of(&gate, &ghost.tickets["t01"]));
        assert!(
            matches!(&failed, Err(error) if error.is_out_of_files()),
            "the written name is never handed out as a directory: {failed:?}"
        );
        let failed = out_of_files(|| programme("ghost").problems(&gate));
        assert!(
            matches!(&failed, Err(error) if error.is_out_of_files()),
            "{failed:?}"
        );
    }

    /// A match by origin beside an unread checkout is not certain enough for
    /// a caller that must not guess.
    #[test]
    fn checkout_named_refuses_an_origin_match_beside_an_unread_checkout() {
        let root = greenlift_core::test_support::short_temp_dir("named-unread");
        checkout_at(&root, "new-name", Some("git@host:owner/old-name.git"));
        let broken = checkout_at(&root, "broken", None);
        append_config(&broken, "[oops\n");
        assert_eq!(named(&root, "new-name").as_deref(), Some("new-name"));
        let why = checkout_named(&Gate::new(2), &root, "old-name").expect_err("unsure");
        assert!(
            why.starts_with("`old-name` matches `new-name` by origin, but could not read"),
            "{why}"
        );
    }

    #[test]
    fn repos_of_names_each_checkout_directory_once() {
        let root = greenlift_core::test_support::short_temp_dir("repos-of");
        let checkout = root.join("new-name");
        std::fs::create_dir(&checkout).expect("dir");
        git(&checkout, &["init", "-q"]);
        let repos = || {
            let programme = Programme::assemble(
                checkout.join("docs/programmes/p"),
                "p".to_string(),
                checkout.clone(),
                "",
                vec![(
                    "t1".to_string(),
                    "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"open\"\n\
                     repos = [\"old-name\", \"new-name\"]\n+++\n# T\n"
                        .to_string(),
                )],
            );
            programme
                .repos_of(&Gate::new(2), &programme.tickets["t1"])
                .expect("repos")
        };
        assert_eq!(repos(), ["old-name", "new-name"]);
        git(
            &checkout,
            &["remote", "add", "origin", "git@host:owner/old-name.git"],
        );
        assert_eq!(repos(), ["new-name"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_git_that_cannot_start_for_lack_of_descriptors_is_out_of_files() {
        let repo = Path::new("/work/repo");
        let emfile = || Err(RunError::Spawn(greenlift_core::procs::out_of_files_error()));
        let gate = Gate::new(1);
        let error = run_git(&gate, repo, emfile).expect_err("no process");
        assert!(error.is_out_of_files(), "{error}");
        assert_eq!(
            error.to_string(),
            "git failed in /work/repo: too many open files"
        );
        let tries = std::cell::Cell::new(0);
        let counted = || {
            tries.set(tries.get() + 1);
            Err(RunError::Spawn(greenlift_core::procs::out_of_files_error()))
        };
        assert!(run_git(&gate, repo, counted).is_err_and(|e| e.is_out_of_files()));
        assert_eq!(tries.get(), 2, "tried once more alone, then given up");
        let tries = std::cell::Cell::new(0);
        let then_starts = || {
            tries.set(tries.get() + 1);
            if tries.get() == 1 {
                return Err(RunError::Spawn(greenlift_core::procs::out_of_files_error()));
            }
            let mut command = greenlift_core::git::git_command(Path::new("."));
            command.arg("--version");
            greenlift_core::procs::run_with_timeout(command, GIT_TIMEOUT, None, None)
        };
        let version = run_git(&gate, repo, then_starts).expect("the retry starts");
        assert!(version.starts_with("git version"), "{version}");
        let other = || Err(RunError::Spawn(std::io::ErrorKind::NotFound.into()));
        let error = run_git(&gate, repo, other).expect_err("no process");
        assert!(matches!(error, ProgrammeError::Git { .. }), "{error}");
    }

    #[test]
    fn out_of_files_is_never_read_as_no_ref_an_unborn_head_or_no_programmes() {
        let repo = committed_repo("load-oof");
        let gate = Gate::new(4);
        out_of_files(|| {
            assert!(origin_default(&gate, &repo)
                .expect_err("no answer")
                .is_out_of_files());
            assert!(origin_view_noted(&gate, &repo).is_err_and(|e| e.is_out_of_files()));
            assert!(checkout_state(&gate, &repo).is_err_and(|e| e.is_out_of_files()));
            assert!(
                may_hold_programmes(&gate, &repo),
                "a repository git cannot read is read, not dropped"
            );
        });
    }

    #[test]
    fn a_missing_origin_and_an_unborn_head_read_as_before() {
        let repo = committed_repo("load-no-origin");
        let gate = Gate::new(4);
        assert_eq!(origin_default(&gate, &repo).expect("answered"), None);
        let (view, note) = origin_view_noted(&gate, &repo).expect("answered");
        assert!(view.is_none() && note.is_none());
        assert!(!may_hold_programmes(&gate, &repo));
        let unborn = greenlift_core::test_support::short_temp_dir("load-unborn");
        git(&unborn, &["init", "-q"]);
        let state = checkout_state(&gate, &unborn).expect("an unborn HEAD reads");
        assert!(state.dirty.is_empty());
    }

    #[test]
    fn a_failing_fetch_with_one_permit_left_returns() {
        let local = committed_repo("fetch-one-permit");
        git(
            &local,
            &["remote", "add", "origin", "/nonexistent/f74-upstream"],
        );
        // One permit: the fetch takes it, and must give it back before
        // `lock_files` asks for one.
        let gate = std::sync::Arc::new(Gate::new(1));
        let (sent, done) = std::sync::mpsc::channel();
        let path = local.to_path_buf();
        std::thread::spawn(move || {
            drop(sent.send(fetch_origin(&gate, &path, Duration::from_secs(10))));
        });
        let fetched = done.recv_timeout(Duration::from_secs(30));
        let failure = fetched
            .expect("the fetch returned with one permit left")
            .expect_err("no such origin");
        assert!(
            matches!(failure.kind, FetchFailureKind::Git(_)),
            "{failure}"
        );
    }

    #[test]
    fn a_programme_dir_uses_the_platform_separator_only() {
        let found = Found {
            repo: PathBuf::from("work").join("repo"),
            checkout: PathBuf::from("work").join("repo"),
            slug: "alpha".to_owned(),
            source: Source::WorkingTree,
        };
        let sep = std::path::MAIN_SEPARATOR_STR;
        let want = ["work", "repo", "docs", "programmes", "alpha"].join(sep);
        assert_eq!(found.dir().to_string_lossy(), want);
    }

    fn git(dir: &Path, args: &[&str]) {
        let out = greenlift_core::git::git_command(dir)
            .args([
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@example.com",
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// Commits `docs/plans/x.md` with `body` on a new branch `name`.
    fn branch_with_plan(repo: &Path, name: &str, body: &str) {
        git(repo, &["checkout", "-q", "-b", name]);
        std::fs::create_dir_all(repo.join("docs/plans")).expect("dir");
        std::fs::write(repo.join("docs/plans/x.md"), body).expect("plan");
        git(repo, &["add", "-A"]);
        git(repo, &["commit", "-q", "-m", "plan"]);
        git(repo, &["checkout", "-q", "-"]);
    }

    fn plan_of(repo: &Path, id: &str) -> BranchPlan {
        branch_plan(&Gate::new(4), repo, "p", id, "alpha:p/t2").expect("answered")
    }

    fn branch_plan_answers(repo: &Path) {
        assert_eq!(plan_of(repo, "t2"), BranchPlan::NoBranch);
        // A branch whose tree has no docs/plans.
        git(repo, &["branch", "prog/p/t2"]);
        assert_eq!(plan_of(repo, "t2"), BranchPlan::Missing);
        // Another ticket's branch names t2, and t2 has no branch of its own.
        branch_with_plan(repo, "prog/p/t20", "---\nticket: alpha:p/t2\n---\n");
        git(repo, &["branch", "-D", "prog/p/t2"]);
        assert_eq!(plan_of(repo, "t2"), BranchPlan::NoBranch);
        branch_with_plan(repo, "prog/p/t2", "---\nticket: alpha:p/t20\n---\n");
        assert_eq!(plan_of(repo, "t2"), BranchPlan::Missing);
        git(repo, &["branch", "-D", "prog/p/t2"]);
        branch_with_plan(repo, "prog/p/t2", "---\nticket: alpha:p/t2\n---\n");
        assert_eq!(plan_of(repo, "t2"), BranchPlan::Named);
        git(repo, &["branch", "-D", "prog/p/t2"]);
        branch_with_plan(
            repo,
            "prog/p/t2",
            "---\r\nticket: \"alpha:p/t2\"  # why\r\n---\r\n",
        );
        assert_eq!(plan_of(repo, "t2"), BranchPlan::Named);
        // A local ref without the plan beside an origin ref with it.
        git(repo, &["branch", "-D", "prog/p/t2"]);
        git(repo, &["branch", "prog/p/t2"]);
        assert_eq!(plan_of(repo, "t2"), BranchPlan::Missing);
        git(
            repo,
            &["update-ref", "refs/remotes/origin/prog/p/t2", "prog/p/t20"],
        );
        assert_eq!(plan_of(repo, "t2"), BranchPlan::Named);
    }

    #[test]
    fn branch_plan_reads_the_committed_plans_of_the_ticket_branch() {
        let repo = committed_repo("load-branch-plan");
        branch_plan_answers(&repo);
    }

    #[test]
    fn a_hyphenated_slug_and_ticket_id_are_read_whole() {
        let repo = committed_repo("load-hyphen");
        let (slug, id) = ("follow-ups", "f248-some-slug");
        let key = "alpha:follow-ups/f248-some-slug";
        let plan =
            |asked: &str| branch_plan(&Gate::new(4), &repo, slug, asked, key).expect("answered");
        branch_with_plan(
            &repo,
            &format!("prog/{slug}/{id}"),
            &format!("---\nticket: {key}\n---\n"),
        );
        assert_eq!(plan(id), BranchPlan::Named);
        // A shorter id that is a prefix of the hyphenated one has no branch.
        assert_eq!(plan("f248"), BranchPlan::NoBranch);
        let heads = ref_heads(&Gate::new(4), &repo, slug, None).expect("heads");
        let tickets: Vec<&str> = heads.iter().map(|h| h.ticket.as_str()).collect();
        assert_eq!(tickets, [id]);
        // A slug that is a prefix of the hyphenated one sees nothing.
        assert!(ref_heads(&Gate::new(4), &repo, "follow", None)
            .expect("heads")
            .is_empty());
    }

    #[test]
    fn branch_plan_answers_the_same_under_the_users_grep_config() {
        let repo = committed_repo("load-branch-plan-cfg");
        for (key, value) in [
            ("grep.lineNumber", "true"),
            ("grep.column", "true"),
            ("grep.patternType", "fixed"),
        ] {
            git(&repo, &["config", key, value]);
        }
        branch_plan_answers(&repo);
    }

    #[test]
    fn branch_plan_is_an_error_when_git_cannot_read_the_repository() {
        let scratch = greenlift_core::test_support::short_temp_dir("load-branch-plan-err");
        let error = branch_plan(&Gate::new(4), &scratch, "p", "t2", "k");
        assert!(error.is_err());
    }

    #[test]
    fn raw_trees_keep_each_slugs_new_trees_and_skip_blobs_nesting_and_deletions() {
        let (a1, a2, b1) = ("a".repeat(40), "b".repeat(40), "c".repeat(40));
        let zero = "0".repeat(40);
        let printed = [
            format!(":040000 040000 {zero} {a1} M"),
            "docs".to_string(),
            format!(":040000 040000 {zero} {a1} M"),
            "docs/programmes/alpha".to_string(),
            format!(":100644 100644 {zero} {b1} M"),
            "docs/programmes/alpha/map.md".to_string(),
            format!("\n:040000 040000 {a1} {a2} M"),
            "docs/programmes/alpha".to_string(),
            format!(":040000 040000 {zero} {b1} A"),
            "docs/programmes/beta/nested".to_string(),
            format!(":040000 000000 {b1} {zero} D"),
            "docs/programmes/gone".to_string(),
            String::new(),
        ]
        .join("\0");
        let trees = raw_trees(&printed);
        assert_eq!(trees.keys().collect::<Vec<_>>(), vec!["alpha"]);
        assert_eq!(trees["alpha"], BTreeSet::from([a1, a2]));
    }

    #[test]
    fn a_held_pause_keeps_a_programme_out_of_ready_until_its_day() {
        let scratch = greenlift_core::test_support::short_temp_dir("load-pause");
        let repo = scratch.to_path_buf();
        git(&repo, &["init", "-q"]);
        let ticket = "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"open\"\n+++\n# T\n\n## Question\n\nq\n";
        let body = "# M\n\n## Destination\n\nx\n";
        for (slug, until) in [("held", "2999-01-01"), ("lifted", "2000-01-01")] {
            let dir = programme_path(&repo, slug);
            std::fs::create_dir_all(&dir).expect("dir");
            std::fs::write(
                dir.join(MAP_FILE),
                format!(
                    "+++\nstatus = \"standing\"\npause = {{ reason = \"r\", until = \"{until}\" }}\n+++\n{body}"
                ),
            )
            .expect("map");
            std::fs::write(dir.join("t1.md"), ticket).expect("ticket");
        }
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", "maps"]);
        let found = |slug: &str| Found {
            repo: repo.clone(),
            checkout: repo.clone(),
            slug: slug.to_string(),
            source: Source::WorkingTree,
        };
        let ready = super::super::frontier::ready(
            &Gate::new(4),
            vec![found("held"), found("lifted")],
            Vec::new(),
            None,
            0,
        );
        let slugs: Vec<&str> = ready.rows.iter().map(|row| row.slug.as_str()).collect();
        assert_eq!(slugs, ["lifted"]);
    }

    #[test]
    fn a_load_records_the_handoff_from_either_source_and_ready_collects_it() {
        let scratch = greenlift_core::test_support::short_temp_dir("load-handoff");
        let repo = scratch.to_path_buf();
        git(&repo, &["init", "-q"]);
        for (slug, map) in [
            (
                "handed",
                "# H\n\n## Destination\n\nx\n\n## Handoff\n\nnext\n",
            ),
            (
                "plain",
                "# P\n\n## Destination\n\nx\n\n```\n## Handoff\n```\n",
            ),
        ] {
            let dir = programme_path(&repo, slug);
            std::fs::create_dir_all(&dir).expect("dir");
            std::fs::write(dir.join(MAP_FILE), map).expect("map");
        }
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", "maps"]);
        let found = |slug: &str, source: Source| Found {
            repo: repo.clone(),
            checkout: repo.clone(),
            slug: slug.to_string(),
            source,
        };
        for source in [Source::WorkingTree, Source::Ref("HEAD".to_string())] {
            let handed = found("handed", source.clone())
                .load(&Gate::new(4))
                .expect("loads");
            let plain = found("plain", source.clone())
                .load(&Gate::new(4))
                .expect("loads");
            assert!(handed.handoff, "{source:?}");
            assert!(!plain.handoff, "a fenced heading is not one: {source:?}");
        }
        let ready = super::super::frontier::ready(
            &Gate::new(4),
            vec![
                found("handed", Source::Ref("HEAD".to_string())),
                found("plain", Source::WorkingTree),
            ],
            Vec::new(),
            None,
            0,
        );
        assert_eq!(
            ready.handoffs.into_iter().collect::<Vec<_>>(),
            vec!["handed".to_string()]
        );
    }

    #[test]
    fn a_slug_that_fails_to_choose_is_unreadable_beside_a_good_one() {
        let slugs = ["bad".to_string(), "good".to_string()];
        let good = Found {
            repo: PathBuf::from("/work/repo"),
            checkout: PathBuf::from("/work/repo"),
            slug: "good".to_string(),
            source: Source::WorkingTree,
        };
        let chosen = vec![
            Err(ProgrammeError::Git {
                repo: PathBuf::from("/work/repo"),
                detail: "broken".to_string(),
            }),
            Ok(Choice {
                found: Some(good),
                set_aside: None,
            }),
        ];
        let Settled {
            found,
            unreadable,
            notes,
            ..
        } = settle(Path::new("/work/repo"), slugs.iter(), chosen);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].slug, "good");
        assert_eq!(
            unreadable,
            vec![PathBuf::from("/work/repo/docs/programmes/bad")]
        );
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("broken"), "{notes:?}");
    }

    #[test]
    fn a_fetch_past_the_backstop_is_stopped_and_leaves_no_lock() {
        let scratch = greenlift_core::test_support::short_temp_dir("fetch-backstop");
        let upstream = scratch.join("upstream");
        let local = scratch.join("local");
        for repo in [&upstream, &local] {
            std::fs::create_dir_all(repo).expect("dir");
            git(repo, &["init", "-q"]);
            git(repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
        }
        let url = upstream.to_str().expect("utf8");
        git(&local, &["remote", "add", "origin", url]);
        git(
            &local,
            &[
                "config",
                "remote.origin.uploadpack",
                "sleep 60; git-upload-pack",
            ],
        );
        let started = std::time::Instant::now();
        let failure =
            fetch_origin(&Gate::new(4), &local, Duration::from_secs(1)).expect_err("it hangs");
        assert!(
            matches!(failure.kind, FetchFailureKind::TimedOut(after) if after == Duration::from_secs(1)),
            "{failure}"
        );
        assert_eq!(failure.to_string(), "timed out after 1 s");
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
        assert_eq!(lock_files(&Gate::new(4), &local), Vec::<PathBuf>::new());
    }

    #[test]
    fn the_telling_line_is_the_fatal_one() {
        assert_eq!(
            telling_line("warning: redirecting\nfatal: repository not found\n").as_deref(),
            Some("fatal: repository not found")
        );
        assert_eq!(
            telling_line("\n  remote: Not found.\n").as_deref(),
            Some("remote: Not found.")
        );
        assert_eq!(telling_line(""), None);
    }

    #[test]
    fn a_cat_file_batch_is_split_into_its_objects() {
        let printed = "a1 blob 3\nabc\nb2 missing\nc3 blob 0\n\n";
        assert_eq!(
            batch_contents(printed),
            [Some("abc".to_string()), None, Some(String::new())]
        );
    }
}
