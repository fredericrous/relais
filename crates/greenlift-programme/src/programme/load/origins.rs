use super::super::gitgate::{Ceiling, Gate, OriginAsk};
use super::super::merge_driver::shell_quote;
use super::super::model::MAP_FILE;
use super::super::par::par_map;
use super::super::repos::{self, Absent, Repos};
use super::{
    checkout_state, choose, git_failed, git_stdout, is_removed, linked_worktrees, local_slugs,
    main_checkout, may_hold_programmes, origin_view, programme_path, programme_rel, read_error,
    run_git_refusable, telling_line, Choice, Found, OriginView, Programme, ProgrammeError, Source,
    Started,
};
use greenlift_core::procs::{Ended, ProcessEnd};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

/// The last path segment of a remote URL, without a trailing `.git`.
pub(super) fn origin_name(url: &str) -> Option<&str> {
    let url = url.trim().trim_end_matches('/');
    let url = url.strip_suffix(".git").unwrap_or(url);
    url.rsplit(['/', ':']).next().filter(|n| !n.is_empty())
}

/// The `origin` of each main checkout directly under a root, and why any of
/// them could not be read.
pub(super) struct Origins {
    /// Each checkout's directory and the repository name of its origin.
    pub(super) found: Vec<(String, String)>,
    /// One message per checkout that could not be read.
    pub(super) unread: Vec<String>,
}

impl Origins {
    /// The directory of the only checkout whose origin is named `name`: two
    /// claimants resolve nothing.
    pub(super) fn only_dir(&self, name: &str) -> Option<&str> {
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
pub(super) fn read_origins(gate: &Gate, root: &Path) -> Result<Origins, ProgrammeError> {
    let mut origins = Origins {
        found: Vec::new(),
        unread: Vec::new(),
    };
    let mut checkouts = Vec::new();
    for entry in std::fs::read_dir(root).map_err(read_error(root))? {
        let entry = entry.map_err(read_error(root))?;
        if repos::is_temporary(&entry.file_name()) {
            continue;
        }
        let path = entry.path();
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
    let numbered: Vec<(usize, &PathBuf)> = checkouts.iter().enumerate().collect();
    // Only checkouts after a failed one are left out, so the first failing
    // path is always among those read.
    // An inherited unread checkout is known to fail before any read starts.
    let first_inherited = checkouts
        .iter()
        .position(|checkout| inherited_detail(gate, &checkout_key(checkout)).is_some());
    let first_failed = AtomicUsize::new(first_inherited.unwrap_or(usize::MAX));
    let reads = par_map(&numbered, |&(index, checkout)| {
        if index > first_failed.load(Ordering::SeqCst) {
            return None;
        }
        let read = read_origin(gate, checkout);
        if read.is_err() {
            first_failed.fetch_min(index, Ordering::SeqCst);
        }
        Some(read)
    });
    for (checkout, read) in checkouts.iter().zip(reads) {
        let Some(read) = read else {
            break;
        };
        let output = read?;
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
            Ended::Exited(_) | Ended::TimedOut | Ended::Cancelled | Ended::Signalled => {
                let why = telling_line(&output.stderr).unwrap_or_else(|| output.ended.describe());
                let git_dir = shell_quote(&checkout.join(".git").display().to_string());
                origins.unread.push(format!(
                    "could not read the origin of {}: {why}; a renamed checkout there is not \
                     matched; to see why, run: git --git-dir={git_dir} remote get-url origin",
                    checkout.display()
                ));
            }
        }
    }
    Ok(origins)
}

/// The path the gate knows a checkout by.
pub(super) fn checkout_key(checkout: &Path) -> PathBuf {
    std::fs::canonicalize(checkout).unwrap_or_else(|_| checkout.to_path_buf())
}

/// [`inherited_detail`] for a checkout the pass timed out on, else `None`.
pub(super) fn timed_out_detail(gate: &Gate, key: &Path) -> Option<String> {
    let timed_out = gate.inherited_unread().timed_out;
    let hung = timed_out.iter().any(|path| path == key);
    hung.then(|| inherited_detail(gate, key)).flatten()
}

/// Why `key` is not read when the drive pass could not read it; `None` when
/// the pass named no such checkout. The command shown reads this checkout when
/// it timed out, else the one [`command_target`] picks from the pass's lists,
/// which the drive line picks too; none when its path cannot be copied. A
/// checkout left unread says why: which one timed out, escaped, else that slow
/// reads used up the shared time.
pub(super) fn inherited_detail(gate: &Gate, key: &Path) -> Option<String> {
    let inherited = gate.inherited_unread();
    let own = inherited.timed_out.iter().find(|path| *path == key);
    let target = if let Some(own) = own {
        command_target(std::slice::from_ref(own), &[])
    } else if inherited.not_read.iter().any(|path| path == key) {
        command_target(&inherited.timed_out, &inherited.not_read)
    } else {
        return None;
    };
    let mut detail = "not read: the drive pass could not read this origin".to_string();
    if own.is_none() {
        // With any timed out, the target comes from that group.
        if let Some(first) = inherited.timed_out.first() {
            let hung = target.unwrap_or(first);
            detail.push_str(&format!("; {} timed out", shown_path(hung)));
        } else {
            detail.push_str("; slow origin reads used up the time they share");
        }
    }
    if let Some(target) = target {
        detail.push_str(&format!(
            "; to see why (Ctrl-C if it hangs), run: {}",
            origin_command(target)
        ));
    }
    Some(detail)
}

/// `git remote get-url origin` in `checkout`, run to an exit. A checkout
/// is asked once per command (the gate remembers its answer), and the reads
/// of every checkout share one wall in sum ([`Gate::origin_read`]): past it,
/// no read starts and the checkout is unread. A checkout is known by its
/// canonical path, so two spellings of one root ask it once.
fn read_origin(gate: &Gate, checkout: &Path) -> Result<ProcessEnd, ProgrammeError> {
    let key = checkout_key(checkout);
    let output = match gate.ask_origin(&key) {
        OriginAsk::Answered(answer) => answer,
        OriginAsk::Mine(ticket) => {
            let (output, cut_short) = ask_origin(gate, checkout, &key)?;
            // Only an exit or a timeout answers: a git killed from outside
            // is asked again.
            if matches!(output.ended, Ended::Exited(_) | Ended::TimedOut) {
                ticket.answer(output.clone(), cut_short);
            }
            output
        }
    };
    match output.ended {
        Ended::Exited(_) => Ok(output),
        Ended::TimedOut | Ended::Cancelled | Ended::Signalled => Err(git_failed(checkout, &output)),
    }
}

/// `checkout`'s `origin` url, read as the name resolution reads it: through the
/// gate's shared wall, once per command, never in a checkout the drive pass
/// could not read. `None` when it did not exit 0 or printed no url.
pub fn origin_url(gate: &Gate, checkout: &Path) -> Option<String> {
    let output = read_origin(gate, checkout).ok()?;
    let url = output.stdout.trim();
    (matches!(output.ended, Ended::Exited(0)) && !url.is_empty()).then(|| url.to_string())
}

/// One read of `checkout`'s origin, within what is left of the shared wall;
/// `key` is the checkout as the gate knows it. Also says whether it was cut
/// short: it started with less than half the shared wall left, so a timeout
/// there says little about the checkout.
fn ask_origin(
    gate: &Gate,
    checkout: &Path,
    key: &Path,
) -> Result<(ProcessEnd, bool), ProgrammeError> {
    // The git dir is named so that a damaged `.git` never answers with the
    // origin of a repository around it.
    let args = ["--git-dir=.git", "remote", "get-url", "origin"];
    let cut_short = std::cell::Cell::new(false);
    let output = run_git_refusable(gate, Ceiling::Origin, checkout, |wall| {
        let Some(read) = gate.origin_read(key) else {
            return Ok(Started::Refused);
        };
        #[cfg(test)]
        let _running = gate.note_spawn(checkout, &args)?;
        let mut command = greenlift_core::git::git_command(checkout);
        command.args(args);
        let tighter = read.left < wall;
        cut_short.set(read.left < gate.origin_reads_wall() / 2);
        let ran = greenlift_core::procs::run_with_timeout(
            command,
            wall.min(read.left),
            None,
            super::cancel(),
        )?;
        Ok(if tighter {
            Started::RanTighter(ran)
        } else {
            Started::Ran(ran)
        })
    })?;
    match output {
        Some(output) => Ok((output, cut_short.get())),
        None => Err(ProgrammeError::Git {
            repo: checkout.to_path_buf(),
            detail: inherited_detail(gate, key).unwrap_or_else(|| {
                let unread = gate.origins_unread();
                spent_wall(
                    gate.origin_reads_wall(),
                    &unread.timed_out,
                    &unread.not_read,
                )
            }),
        }),
    }
}

/// `path` for a message of one line: each control character is escaped, and
/// every other character is printed as it is.
pub fn shown_path(path: &Path) -> String {
    let mut shown = String::new();
    for c in path.display().to_string().chars() {
        if c.is_control() {
            shown.extend(c.escape_default());
        } else {
            shown.push(c);
        }
    }
    shown
}

/// The checkout whose origin a message offers to read: the first timed-out one
/// in path order, or the first not read when none timed out. A path whose
/// command cannot be copied (a control character, or not UTF-8) is passed over.
pub fn command_target<'a>(timed_out: &'a [PathBuf], not_read: &'a [PathBuf]) -> Option<&'a Path> {
    let group = if timed_out.is_empty() {
        not_read
    } else {
        timed_out
    };
    group.iter().map(PathBuf::as_path).find(|path| {
        path.to_str()
            .is_some_and(|text| !text.contains(char::is_control))
    })
}

/// The command that shows why the origin of `checkout` was not read.
pub fn origin_command(checkout: &Path) -> String {
    let git_dir = shell_quote(&checkout.join(".git").display().to_string());
    format!("git --git-dir={git_dir} remote get-url origin")
}

/// Why a read did not start: the shared wall was used up, by a checkout that
/// timed out when there is one, else by slow reads; with the command that shows
/// why, when a path allows one.
fn spent_wall(wall: Duration, timed_out: &[PathBuf], not_read: &[PathBuf]) -> String {
    let secs = wall.as_secs();
    let target = command_target(timed_out, not_read);
    let command = target
        .map(|target| {
            format!(
                "; to see why (Ctrl-C if it hangs), run: {}",
                origin_command(target)
            )
        })
        .unwrap_or_default();
    match timed_out.first() {
        Some(first) => format!(
            "not read: the {secs} s the origin reads of one command share were used up; \
             {} timed out{command}",
            shown_path(target.unwrap_or(first))
        ),
        None => format!(
            "not read: slow origin reads used up the {secs} s they share in one command{command}"
        ),
    }
}

/// What written repository names resolve to under a root.
#[derive(Debug)]
pub(super) struct NameResolution {
    /// Each single-component name and its checkout directory, if it has one.
    pub(super) dirs: BTreeMap<String, Option<String>>,
    /// Why some checkouts could not be read; empty when no name needed an
    /// origin.
    pub(super) unread: Vec<String>,
}

/// The repositories removed from under `root`, or why the list is unread.
fn removed_under(root: &Path) -> (Vec<Absent>, Option<String>) {
    let Ok(state_dir) = greenlift_core::paths::state_dir() else {
        return (Vec::new(), None); // no state directory: nothing was ever removed
    };
    match Repos::in_state_dir(&state_dir).absent(root) {
        Ok(absent) => (absent, None),
        Err(error) => (Vec::new(), Some(format!("removed repositories: {error}"))),
    }
}

/// The one rule for every reader of a written name: the directory of that
/// name when it is a checkout, else the only checkout whose `origin` has that
/// repository name (a renamed checkout directory). A name that is not one
/// path component is never resolved. A repository greenlift removed to make room
/// (t71) answers as if it were there: its directory may be absent.
pub(super) fn resolve_names(
    gate: &Gate,
    root: &Path,
    names: &BTreeSet<&str>,
) -> Result<NameResolution, ProgrammeError> {
    let mut dirs = BTreeMap::new();
    let mut origins = None;
    let (removed, removed_unread) = removed_under(root);
    for &name in names {
        let mut components = Path::new(name).components();
        if !matches!(
            (components.next(), components.next()),
            (Some(std::path::Component::Normal(_)), None)
        ) {
            continue;
        }
        let on_disk = root.join(name).is_dir() && root.join(name).join(".git").exists();
        let dir = if on_disk || removed.iter().any(|absent| absent.name == name) {
            Some(name.to_string())
        } else {
            let read = match origins.take() {
                Some(read) => read,
                None => {
                    let mut read = read_origins(gate, root)?;
                    // A removed checkout still claims its origin's name.
                    read.found.extend(removed.iter().filter_map(|absent| {
                        let origin = origin_name(&absent.origin)?;
                        Some((absent.name.clone(), origin.to_string()))
                    }));
                    read.unread.extend(removed_unread.clone());
                    read
                }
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
pub(in crate::programme) fn checkout_named(
    gate: &Gate,
    root: &Path,
    name: &str,
) -> Result<String, String> {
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
        let entry = entry.map_err(read_error(root))?;
        let path = entry.path();
        if !repos::is_temporary(&entry.file_name()) && path.join(".git").is_dir() {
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

pub(super) fn commit_time(gate: &Gate, dir: &Path, args: &[&str]) -> Option<i64> {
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
pub(super) fn origin_view_noted(
    gate: &Gate,
    repo: &Path,
) -> Result<(Option<OriginView>, Option<String>), ProgrammeError> {
    match origin_view(gate, repo) {
        Ok(view) => Ok((view, None)),
        // A signal answered nothing: no fallback is read for it.
        Err(error) if error.is_out_of_files() || error.is_interrupted() => Err(error),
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
    // threads start are bounded by the git gate (`super::super::gitgate`), sized
    // from the open-file limit, not by the thread count.
    let linked = linked_worktrees(repo);
    let (view_noted, main_state, linked_states) = std::thread::scope(|scope| {
        let view = super::super::spawn_worker(scope, || origin_view_noted(gate, repo));
        let main_state = super::super::spawn_worker(scope, || checkout_state(gate, repo));
        let linked_states: Vec<_> = linked
            .iter()
            .map(|path| super::super::spawn_worker(scope, move || checkout_state(gate, path)))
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
            Err(error) if error.is_interrupted() => return Err(error),
            Err(_) if is_removed(path) => {} // it holds no work to miss
            Err(error) => notes.push(format!("{}: {error}; skipped", path.display())),
        }
    }
    let mut slugs: BTreeSet<String> = states.iter().flat_map(|s| local_slugs(&s.path)).collect();
    if let Some(view) = &view {
        slugs.extend(view.slugs.iter().cloned());
    }
    let mut chosen: Vec<_> = std::thread::scope(|scope| {
        let handles: Vec<_> = slugs
            .iter()
            .map(|slug| {
                let (states, view) = (&states, view.as_ref());
                super::super::spawn_worker(scope, move || choose(gate, repo, slug, states, view))
            })
            .collect();
        handles.into_iter().map(join_scoped).collect()
    });
    // A signal answered nothing: the listing ends, with no note per slug.
    let stopped =
        |choice: &Result<_, ProgrammeError>| matches!(choice, Err(e) if e.is_interrupted());
    if let Some(at) = chosen.iter().position(stopped) {
        // `stopped` matched an error, so this returns it.
        chosen.swap_remove(at)?;
    }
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
pub(super) fn settle<'a>(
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
pub(super) struct Settled {
    pub(super) found: Vec<Found>,
    pub(super) unreadable: Vec<PathBuf>,
    pub(super) notes: Vec<String>,
    pub(super) out_of_files: Vec<PathBuf>,
}

/// The value of a scoped thread; a panic in it is re-raised here, as it
/// would have been had the work run on this thread.
pub(super) fn join_scoped<T>(handle: std::thread::ScopedJoinHandle<'_, T>) -> T {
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
    /// Lines for stderr, but for the one in `set_aside`.
    pub notes: Vec<String>,
    /// The line naming local work set aside for origin, kept apart so a
    /// second resolution of the same map in one command can leave it out.
    pub set_aside: Option<String>,
}

/// Where `frontier`, `show` and `check` read a located programme from
/// (SPEC §31): its checkout's files when they hold local work no older than
/// origin's last change, else origin's default branch when it holds the
/// programme, else the files. Local work set aside is named in a note, so
/// a `check` that passes on origin never hides the edits it did not read.
pub fn resolve(gate: &Gate, located: &Located) -> Result<Resolved, ProgrammeError> {
    // Neither read holds a permit of the gate while it waits for one.
    let (view_noted, state) = std::thread::scope(|scope| {
        let view = super::super::spawn_worker(scope, || origin_view_noted(gate, &located.repo));
        let state = checkout_state(gate, &located.checkout);
        (join_scoped(view), state)
    });
    let (view, note) = view_noted?;
    let notes: Vec<String> = note.into_iter().collect();
    let state = state?;
    let choice = choose(
        gate,
        &located.repo,
        &located.slug,
        std::slice::from_ref(&state),
        view.as_ref(),
    )?;
    let set_aside = choice.set_aside.as_ref().map(|rev| {
        format!(
            "{}: local work older than {rev}'s last change; reading {rev} (commit or edit the files to read yours)",
            located.dir.display()
        )
    });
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
    Ok(Resolved {
        found,
        notes,
        set_aside,
    })
}

impl Found {
    /// [`Self::load`], or the programme as the main checkout resolves it when
    /// the linked worktree that held this copy was removed since the listing,
    /// with the lines that resolution has for stderr. A copy still on disk
    /// that does not load is an error.
    pub fn load_or_main(&self, gate: &Gate) -> Result<(Programme, Vec<String>), ProgrammeError> {
        let error = match self.load(gate) {
            Ok(programme) => return Ok((programme, Vec::new())),
            Err(error) => error,
        };
        let linked = self.source == Source::WorkingTree && self.checkout != self.repo;
        if !linked || !lost_to_a_removal(&error, &self.checkout) {
            return Err(error);
        }
        let main = Located {
            checkout: self.repo.clone(),
            repo: self.repo.clone(),
            slug: self.slug.clone(),
            dir: self.main_dir(),
        };
        let mut resolved = resolve(gate, &main)?;
        resolved.notes.extend(resolved.set_aside.take());
        if !is_removed(&self.checkout) {
            resolved.notes.push(format!(
                "{}: {error}; reading what the main checkout resolves",
                self.dir().display()
            ));
        }
        Ok((resolved.found.load(gate)?, resolved.notes))
    }
}

/// Whether `error`, met reading a linked worktree, is what its removal causes.
/// A removal under way takes the files before `.git`, so a file gone between
/// the listing and its read counts while `.git` still stands.
pub(super) fn lost_to_a_removal(error: &ProgrammeError, checkout: &Path) -> bool {
    let file_gone = matches!(error, ProgrammeError::Read { cause, .. }
        if cause.kind() == std::io::ErrorKind::NotFound);
    !error.is_out_of_files() && (file_gone || is_removed(checkout))
}

/// Whether `ticket` reads `status = "closed"` on its repository's origin
/// default ref; `Err` says why it could not be read, and every caller keeps
/// what the ticket holds (it fails closed). `root` is the directory whose
/// children are the repositories.
pub fn ticket_closed(
    gate: &Gate,
    root: &Path,
    ticket: &super::super::model::TicketRef,
) -> Result<bool, String> {
    let super::super::model::TicketRef { repo, slug, id } = ticket;
    // Never hand git an unresolved directory: it would search the
    // ancestors and could read another repository's ticket.
    let dir = checkout_named(gate, root, repo)?;
    // Removed to make room (t71): the next drive clones it back.
    if !root.join(&dir).exists() {
        return Err(format!(
            "{dir} is not on disk; {}",
            super::super::repos::clone_command(&root.join(&dir))
        ));
    }
    let looked = if dir == *repo {
        String::new()
    } else {
        format!("in `{dir}`, ")
    };
    ticket_closed_in(gate, &root.join(&dir), slug, id).map_err(|why| format!("{looked}{why}"))
}

/// Whether ticket `id` of programme `slug` reads closed on the last fetched
/// default ref of the checkout `checkout`; `Err` says why it could not be
/// read.
pub fn ticket_closed_in(
    gate: &Gate,
    checkout: &Path,
    slug: &str,
    id: &str,
) -> Result<bool, String> {
    let path = format!("docs/programmes/{slug}/{id}.md");
    let text = super::read_at_origin(gate, checkout, &path)?;
    match super::super::parse::parse_ticket(id, &text).0 {
        Some(ticket) => Ok(ticket.status == super::super::model::Status::Closed),
        None => Err(format!("{path} does not parse")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    /// A read that hangs holds one permit; a healthy one is read beside it on
    /// a gate whose core limit is that one permit.
    #[test]
    fn a_held_origin_read_holds_no_other_back() {
        use super::super::super::gitgate::tests::OnSpawn;
        use std::sync::mpsc::{channel, Receiver};
        use std::sync::{Arc, Mutex, PoisonError};

        let scratch = greenlift_core::test_support::short_temp_dir("origin-ceiling");
        let checkout = |name: &str| {
            let path = scratch.join(name);
            std::fs::create_dir_all(&path).expect("dir");
            let url = format!("https://example.invalid/{name}.git");
            for args in [&["init", "-q"][..], &["remote", "add", "origin", &url]] {
                let mut git = greenlift_core::git::git_command(&path);
                assert!(git.args(args).status().expect("git").success(), "{args:?}");
            }
            path
        };
        let (held, healthy) = (checkout("held"), checkout("healthy"));
        let bound = Duration::from_secs(20);

        for budgeted in [false, true] {
            let (started, has_started) = channel::<()>();
            let (release, released) = channel::<()>();
            let released: Mutex<Receiver<()>> = Mutex::new(released);
            let mut gate = Gate::new(1);
            gate.set_origin_limit(2);
            gate.on_spawn = Some(OnSpawn(Arc::new(move |repo: &Path, _: &[&str]| {
                if repo.ends_with("held") {
                    started.send(()).expect("the test listens");
                    let released = released.lock().unwrap_or_else(PoisonError::into_inner);
                    released
                        .recv_timeout(3 * bound)
                        .expect("the test releases the held read");
                }
                Ok(None)
            })));
            let gate = if budgeted {
                gate.budgeted(3 * bound)
            } else {
                gate
            };

            let (read, was_read) = channel();
            let first = std::thread::scope(|scope| {
                scope.spawn(|| origin_url(&gate, &held));
                has_started.recv_timeout(bound).expect("the held read");
                scope.spawn(|| read.send(origin_url(&gate, &healthy)));
                let first = was_read.recv_timeout(bound);
                release.send(()).expect("the held read listens");
                first
            });
            assert_eq!(
                first.expect("the healthy read waited for the held one"),
                Some("https://example.invalid/healthy.git".to_string()),
                "budgeted: {budgeted}"
            );
        }
    }

    #[test]
    fn only_control_characters_are_escaped_in_a_shown_path() {
        assert_eq!(shown_path(Path::new("/r/a\nb\u{1b}c")), r"/r/a\nb\u{1b}c");
        assert_eq!(shown_path(Path::new(r"/r/é '\")), r"/r/é '\");
    }

    #[test]
    fn the_command_target_is_the_first_copyable_path_of_one_group() {
        let timed_out = paths(&["/r/a\n", "/r/b", "/r/c"]);
        let not_read = paths(&["/r/0"]);
        assert_eq!(
            command_target(&timed_out, &not_read),
            Some(Path::new("/r/b"))
        );
        assert_eq!(command_target(&[], &not_read), Some(Path::new("/r/0")));
        // A timed-out path with no command is not replaced by one not read.
        assert_eq!(command_target(&paths(&["/r/a\n"]), &not_read), None);
        assert_eq!(command_target(&[], &[]), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_path_that_is_not_utf_8_has_no_command() {
        use std::os::unix::ffi::OsStrExt;
        let odd = PathBuf::from(std::ffi::OsStr::from_bytes(b"/r/\xff"));
        assert_eq!(command_target(&[odd], &[]), None);
    }

    #[test]
    fn the_refused_read_names_what_used_the_wall_and_a_command_when_one_can_be_copied() {
        let wall = Duration::from_secs(30);
        // Built as production joins it: Windows adds a `\`, which gets quoted.
        let command = |checkout: &str| {
            let git_dir = shell_quote(&Path::new(checkout).join(".git").display().to_string());
            format!("git --git-dir={git_dir} remote get-url origin")
        };
        assert_eq!(
            spent_wall(wall, &paths(&["/r/h"]), &paths(&["/r/a"])),
            format!(
                "not read: the 30 s the origin reads of one command share were used up; \
                 /r/h timed out; to see why (Ctrl-C if it hangs), run: {}",
                command("/r/h")
            )
        );
        assert_eq!(
            spent_wall(wall, &[], &paths(&["/r/a"])),
            format!(
                "not read: slow origin reads used up the 30 s they share in one command; \
                 to see why (Ctrl-C if it hangs), run: {}",
                command("/r/a")
            )
        );
        assert_eq!(
            spent_wall(wall, &paths(&["/r/h\n\u{1b}"]), &paths(&["/r/a"])),
            "not read: the 30 s the origin reads of one command share were used up; \
             /r/h\\n\\u{1b} timed out"
        );
        assert_eq!(
            spent_wall(wall, &[], &paths(&["/r/a\n"])),
            "not read: slow origin reads used up the 30 s they share in one command"
        );
    }
}
