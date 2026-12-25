use super::super::gitgate::Gate;
use super::super::model::MAP_FILE;
use super::{
    answered, git_objects, git_stdout, git_stdout_with_input, origin_for, programme_path,
    programme_rel, Found, ObjectId, Origin, OriginView, ProgrammeError, Source,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Seconds since the epoch of a path's last change, when it has one.
pub(super) fn mtime_unix(path: &Path) -> Option<i64> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    let secs = modified
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    i64::try_from(secs).ok()
}

/// One file `git status` lists under a programme.
pub(super) struct Dirty {
    /// Repository-relative.
    pub(super) path: String,
    pub(super) deleted: bool,
}

/// What one checkout holds under `docs/programmes/`, read once for all of
/// its programmes.
pub(super) struct CheckoutState {
    pub(super) path: PathBuf,
    /// Per slug, the files `git status --porcelain -z -uall` lists under it.
    /// `-uall` names each file of an untracked programme; `-z` keeps odd
    /// names unquoted.
    pub(super) dirty: BTreeMap<String, Vec<Dirty>>,
    /// Per slug, HEAD's tree for its directory.
    pub(super) head_trees: BTreeMap<String, String>,
}

/// The slug a repository-relative path under `docs/programmes/<slug>/` is in.
pub(super) fn slug_of(path: &str) -> Option<&str> {
    let (slug, _) = path.strip_prefix("docs/programmes/")?.split_once('/')?;
    Some(slug).filter(|s| !s.is_empty())
}

pub(super) fn checkout_state(
    gate: &Gate,
    checkout: &Path,
) -> Result<CheckoutState, ProgrammeError> {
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
    let head = answered(git_stdout(
        gate,
        checkout,
        &["rev-parse", "-q", "--verify", "HEAD"],
    ))?;
    let listed = match head {
        Some(printed) => {
            let head = ObjectId::printed_in(checkout, &printed)?;
            git_objects(
                gate,
                checkout,
                &[&head],
                &["ls-tree", "-z", head.as_str(), "docs/programmes/"],
                None,
            )?
        }
        None => String::new(),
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
pub(super) fn changed_at(checkout: &Path, entry: &Dirty) -> Option<i64> {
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
pub(super) fn local_work(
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
pub(super) fn linked_worktrees(repo: &Path) -> Vec<PathBuf> {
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

/// Whether a checkout is no longer one: a worktree removed since it was
/// listed. One that cannot be asked is not known to be removed.
pub(super) fn is_removed(checkout: &Path) -> bool {
    matches!(checkout.join(".git").try_exists(), Ok(false))
}

/// The slugs whose `map.md` a checkout's files hold.
pub(super) fn local_slugs(checkout: &Path) -> BTreeSet<String> {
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
pub(super) struct Choice {
    pub(super) found: Option<Found>,
    /// The ref read instead of a checkout whose local work was older than
    /// its last change: the person may expect their copy to be read.
    pub(super) set_aside: Option<String>,
}

/// Where the programme `slug` of `repo` is read from, among the checkout
/// `states` (the main one first), per SPEC §31: the most recent checkout
/// with local work (a tie goes to the earlier one), when that work is no
/// older than origin's last change to the programme (an edit in the same
/// second is the person's); else origin when it holds the programme.
pub(super) fn choose(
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
        let work = match local_work(gate, state, slug, &origin) {
            // Asked after the failure: asked before the read, a removal
            // during it would still fail the programme.
            Err(error) if !error.is_out_of_files() && is_removed(&state.path) => continue,
            work => work?,
        };
        if let Some(at) = work {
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
