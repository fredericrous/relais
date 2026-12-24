use super::super::gitgate::Gate;
use super::super::model::MAP_FILE;
use super::{
    git_stdout, programme_path, programme_rel, read_error, run_git, Programme, ProgrammeError,
    GIT_TIMEOUT,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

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

    /// Its directory in the main checkout, which outlives the linked worktree
    /// [`Self::dir`] may name, so a later pass is given it. It may be absent
    /// on disk.
    pub fn main_dir(&self) -> PathBuf {
        programme_path(&self.repo, &self.slug)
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

/// The remote-tracking ref of `origin`'s default branch: what
/// `origin/HEAD` points at, else `origin/main` when it exists.
/// Each candidate must resolve to a commit: an `origin/HEAD` left dangling by
/// a renamed upstream branch is skipped, never read.
/// Git out of file descriptors is an error, never read as "no such ref".
pub(super) fn origin_default(gate: &Gate, repo: &Path) -> Result<Option<String>, ProgrammeError> {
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
pub(super) fn answered(
    git_answer: Result<String, ProgrammeError>,
) -> Result<Option<String>, ProgrammeError> {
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
pub(in crate::programme) fn read_at_origin(
    gate: &Gate,
    repo: &Path,
    path: &str,
) -> Result<String, String> {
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
pub(super) fn programmes_at(
    gate: &Gate,
    repo: &Path,
    rev: &str,
) -> Result<BTreeSet<String>, ProgrammeError> {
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
pub(super) struct OriginView {
    pub(super) rev: String,
    pub(super) slugs: BTreeSet<String>,
    /// Every tree each `docs/programmes/<slug>` had in the history of `rev`,
    /// by slug (see [`trees_by_slug`]).
    pub(super) history: BTreeMap<String, BTreeSet<String>>,
}

/// Origin's view of a repository: `None` when it has no default ref, an
/// error when git cannot list the ref it has.
pub(super) fn origin_view(gate: &Gate, repo: &Path) -> Result<Option<OriginView>, ProgrammeError> {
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
pub(super) fn git_stdout_with_input(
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

/// Every tree each `docs/programmes/<slug>` had in the history of `rev`, by
/// slug: a checkout whose tree is one of them has nothing origin lacks, even
/// when its commits were squash- or rebase-merged and so are not in `rev`.
///
/// One `git log` for the whole directory: `-t` prints each changed tree,
/// `-m` a merge's change against every parent, `--root` the first commit's,
/// and `--no-renames` keeps one path per entry.
/// A per-slug `rev-list` and `cat-file` gave the same sets, measured on 22
/// programmes in 9 repositories, at two git processes per programme (t27).
pub(super) fn trees_by_slug(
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
pub(super) fn raw_trees(printed: &str) -> BTreeMap<String, BTreeSet<String>> {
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
pub(super) enum Origin<'a> {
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
    pub(super) fn rev(&self) -> Option<&str> {
        match self {
            Self::Absent => None,
            Self::Lacks { rev } | Self::Holds { rev, .. } => Some(rev),
        }
    }
}

pub(super) fn origin_for<'a>(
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
