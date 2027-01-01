// holds-until: 2027-03-01 — the programme command surface is split into a module per command once the fleet-orchestrator tickets settle
//! Reading a programme from disk or from origin's default branch, choosing
//! between them (SPEC §31), and its branches from git. The one module of
//! this crate area that does I/O; it never writes a map, and its one write
//! is the remote-tracking refs `fetch_origin` updates.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use std::time::Duration;

use greenlift_core::procs::Ended;

use super::gitgate::Gate;

use super::analysis;
use super::claim;
use super::model::{MapDoc, Problem, Status, Ticket, MAP_FILE};
use super::parse::{parse_map, parse_ticket};
use super::waits::Waits;

mod branches;
mod checkout;
mod fetch;
mod git;
mod origins;
mod source;

pub use branches::*;
pub use checkout::*;
pub use fetch::*;
pub use git::*;
pub use origins::*;
pub use source::*;

pub use super::say::shown_path;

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
        /// As for [`Self::OutOfTime`].
        command: Option<String>,
    },
    /// The git gate's budget refused the process or cut it short.
    OutOfTime {
        repo: PathBuf,
        /// The git command, when the caller's message names it.
        command: Option<String>,
    },
    /// A signal the command defers came, so the read stopped.
    Interrupted {
        repo: PathBuf,
        /// As for [`Self::OutOfTime`].
        command: Option<String>,
    },
}

impl ProgrammeError {
    /// Whether git could not start for lack of file descriptors.
    pub fn is_out_of_files(&self) -> bool {
        matches!(self, Self::OutOfFiles { .. })
    }

    /// Whether the git gate's budget cut the read.
    pub fn is_out_of_time(&self) -> bool {
        matches!(self, Self::OutOfTime { .. })
    }

    /// Whether a signal stopped the read.
    pub fn is_interrupted(&self) -> bool {
        matches!(self, Self::Interrupted { .. })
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
                write!(f, "git failed in {}: {detail}", shown_path(repo))
            }
            Self::OutOfFiles {
                repo,
                command: None,
            } => {
                write!(f, "git failed in {}: too many open files", repo.display())
            }
            Self::OutOfFiles {
                repo,
                command: Some(command),
            } => {
                write!(
                    f,
                    "git failed in {}: {command}: too many open files",
                    repo.display()
                )
            }
            Self::OutOfTime {
                repo,
                command: None,
            } => {
                write!(f, "git cut in {}: out of time", repo.display())
            }
            Self::OutOfTime {
                repo,
                command: Some(command),
            } => {
                write!(
                    f,
                    "git failed in {}: {command}: out of time",
                    repo.display()
                )
            }
            Self::Interrupted {
                repo,
                command: None,
            } => {
                write!(f, "git stopped in {}: interrupted", repo.display())
            }
            Self::Interrupted {
                repo,
                command: Some(command),
            } => {
                write!(
                    f,
                    "git failed in {}: {command}: interrupted",
                    repo.display()
                )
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
    /// The commit the programme was read from (`load_at`); `None` for the
    /// working tree, whose hold dates are read at `HEAD`.
    pub rev: Option<String>,
    file_problems: Vec<Problem>,
    /// What each distinct `repos` name the tickets write resolves to; filled
    /// on first use, see `Programme::checkouts`.
    checkouts: OnceLock<NameResolution>,
}

/// `git log -G` for a commit that changed a hold line: `held:`, `held_on` or
/// `held_until`, indented or not, the keys quoted or not (with `-i -E`).
const HOLD_LINE_PATTERN: &str = r#"-G^[[:space:]]*"?(held:|held_on|held_until)"#;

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
        // Resolved once, so the listing and the files are of one commit.
        let commit = git_stdout(
            gate,
            repo,
            &["rev-parse", "--verify", &format!("{rev}^{{commit}}")],
        )
        .map_err(|error| match error {
            ProgrammeError::Git { repo, detail } => ProgrammeError::Git {
                repo,
                detail: format!("{rev} names no commit: {detail}"),
            },
            other => other,
        })?;
        let commit = ObjectId::printed_in(repo, &commit)?;
        let prefix = format!("docs/programmes/{slug}/");
        let names = git_objects(
            gate,
            repo,
            &[&commit],
            &[
                "ls-tree",
                "-z",
                "--name-only",
                commit.as_str(),
                "--",
                &prefix,
            ],
            None,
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
            .map(|file| format!("{}:{prefix}{file}\n", commit.as_str()))
            .collect();
        let printed = git_objects(
            gate,
            repo,
            &[&commit],
            &["cat-file", "--batch"],
            Some(input),
        )?;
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
        let mut programme = Self::assemble(
            repo.join("docs").join("programmes").join(slug),
            slug.to_string(),
            repo_dir,
            &map_text,
            ticket_texts,
        );
        programme.rev = Some(commit.as_str().to_string());
        Ok(programme)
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
            rev: None,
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

    /// The problem of the map's own `lane`, which reads as unset.
    pub fn map_lane_problem(&self) -> Option<&Problem> {
        self.file_problems
            .iter()
            .find(|problem| problem.file == MAP_FILE && problem.message.starts_with("lane "))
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
        waits: &Waits,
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
        let today = chrono::DateTime::from_timestamp(now, 0)
            .map_or_else(|| chrono::Utc::now().date_naive(), |at| at.date_naive());
        Ok(analysis::standings(
            &self.tickets,
            &self.slug,
            &working,
            &holds,
            &self.holds(gate, today)?,
            waits,
        ))
    }

    /// The open tickets held by `held_on` entries alone, every one of which
    /// reads closed on its origin: nothing holds their branches any more. A
    /// read that fails keeps the hold.
    pub fn released_holds(&self, gate: &Gate) -> BTreeSet<String> {
        self.tickets
            .values()
            .filter(|ticket| {
                ticket.status == Status::Open
                    && ticket.handoff_held.is_none()
                    && !ticket.held_on.is_empty()
                    && ticket
                        .held_on
                        .iter()
                        .all(|cause| ticket_closed(gate, &self.root, cause) == Ok(true))
            })
            .map(|ticket| ticket.id.clone())
            .collect()
    }

    /// What each open ticket's hold rests on: whether its `held_on`
    /// tickets read closed on their origins, and the day of the commit that
    /// last changed its hold. Runs git only for tickets with a hold. A date
    /// read cut by a signal, the gate's time or a lack of file descriptors
    /// is an error, never a fact; a `held_on` read that fails is an
    /// unreadable cause, which keeps the hold.
    pub fn holds(
        &self,
        gate: &Gate,
        today: chrono::NaiveDate,
    ) -> Result<analysis::Holds, ProgrammeError> {
        let mut facts = BTreeMap::new();
        let held = self
            .tickets
            .values()
            .filter(|ticket| ticket.status == Status::Open && ticket.has_hold());
        for ticket in held {
            let open = ticket
                .held_on
                .iter()
                .filter_map(|cause| match ticket_closed(gate, &self.root, cause) {
                    Ok(true) => None,
                    Ok(false) => Some(analysis::OpenCause {
                        label: cause.label(),
                        unreadable: None,
                    }),
                    Err(why) => Some(analysis::OpenCause {
                        label: cause.label(),
                        unreadable: Some(why),
                    }),
                })
                .collect();
            let since = match self.hold_day(gate, &ticket.id, today) {
                Ok(day) => Ok(day),
                Err(error)
                    if error.is_interrupted()
                        || error.is_out_of_time()
                        || error.is_out_of_files() =>
                {
                    return Err(error)
                }
                Err(error) => Err(error.to_string()),
            };
            facts.insert(ticket.id.clone(), analysis::HoldFacts { open, since });
        }
        Ok(analysis::Holds { today, facts })
    }

    /// The committer day of the newest commit that changed a hold line of
    /// ticket `id` (any case, indented, a quoted key, as the parser reads
    /// them), at the commit the programme was read from, else `HEAD`; a
    /// committed file with no such commit takes its newest commit, and a file
    /// never committed takes `today`. A read at a commit id cannot change,
    /// so the gate remembers it; `HEAD` is asked every time.
    fn hold_day(
        &self,
        gate: &Gate,
        id: &str,
        today: chrono::NaiveDate,
    ) -> Result<chrono::NaiveDate, ProgrammeError> {
        let rev = self.rev.as_deref().unwrap_or("HEAD");
        let commit = self.rev.as_deref().and_then(ObjectId::parse);
        let path = format!("docs/programmes/{}/{id}.md", self.slug);
        let newest = |pattern: Option<&str>| -> Result<Option<chrono::NaiveDate>, ProgrammeError> {
            let mut args = vec!["log", "-1", "--format=%ct"];
            if let Some(pattern) = pattern {
                args.extend(["-i", "-E", pattern]);
            }
            args.extend([rev, "--", path.as_str()]);
            let printed = match &commit {
                Some(commit) => git_objects(gate, &self.repo_dir, &[commit], &args, None)?,
                None => git_stdout(gate, &self.repo_dir, &args)?,
            };
            let printed = printed.trim();
            if printed.is_empty() {
                return Ok(None);
            }
            printed
                .parse::<i64>()
                .ok()
                .and_then(|secs| chrono::DateTime::from_timestamp(secs, 0))
                .map(|at| Some(at.date_naive()))
                .ok_or_else(|| ProgrammeError::Git {
                    repo: self.repo_dir.clone(),
                    detail: format!("git log printed `{printed}`, not a time"),
                })
        };
        match newest(Some(HOLD_LINE_PATTERN))? {
            Some(day) => Ok(day),
            None => Ok(newest(None)?.unwrap_or(today)),
        }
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

    /// The repository's key on a shared primary ([`shared_repo_key_at`]).
    pub fn shared_repo_key(&self, gate: &Gate) -> Result<Option<String>, ProgrammeError> {
        shared_repo_key_at(gate, &self.repo_dir)
    }
}

/// [`claim::shared_repo_key`] of the `origin` of the repository at `repo`:
/// `None` when it has no `origin` or one that does not parse. A git that
/// fails is an error, never `None`; so is a checkout whose origin read timed
/// out in the drive pass, which is not asked again. One the pass only left
/// unread is asked: this read draws nothing from the shared wall.
pub fn shared_repo_key_at(gate: &Gate, repo: &Path) -> Result<Option<String>, ProgrammeError> {
    if let Some(detail) = origins::timed_out_detail(gate, &origins::checkout_key(repo)) {
        return Err(ProgrammeError::Git {
            repo: repo.to_path_buf(),
            detail,
        });
    }
    let output = git::run_git_ended(gate, repo, |wall| {
        #[cfg(test)]
        let _running = gate.note_spawn(repo, &["remote", "get-url", "origin"])?;
        let mut command = greenlift_core::git::git_command(repo);
        command.args(["remote", "get-url", "origin"]);
        greenlift_core::procs::run_with_timeout(command, wall, None, cancel())
    })?;
    match output.ended {
        Ended::Exited(0) => Ok(claim::shared_repo_key(&output.stdout)),
        // No remote of that name.
        Ended::Exited(2) => Ok(None),
        Ended::Exited(_) | Ended::TimedOut | Ended::Cancelled | Ended::Signalled => {
            Err(git::git_failed(repo, &output))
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
    use crate::programme::gitgate::tests::{OnSpawn, Running};
    use crate::programme::gitgate::OriginsUnread;
    use crate::programme::merge_driver::shell_quote;
    use greenlift_core::procs::RunError;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;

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
            rev: None,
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

    /// `work` with every git call on `gate` out of file descriptors.
    fn out_of_files<T>(gate: &Gate, work: impl FnOnce() -> T) -> T {
        gate.out_of_files.store(true, Ordering::SeqCst);
        let done = work();
        gate.out_of_files.store(false, Ordering::SeqCst);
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
    fn origin_url_is_the_trimmed_url_read_once_per_command() {
        let root = greenlift_core::test_support::short_temp_dir("origin-url");
        let alpha = checkout_at(&root, "alpha", Some("git@host:owner/alpha.git"));
        let bare = checkout_at(&root, "bare", None);
        let gate = Gate::new(2);
        let url = origin_url(&gate, &alpha);
        assert_eq!(url.as_deref(), Some("git@host:owner/alpha.git"));
        assert_eq!(origin_url(&gate, &alpha), url, "the gate's answer");
        assert_eq!(origin_url(&gate, &bare), None, "no origin");
        let asked = gate.spawned(&["--git-dir=.git", "remote", "get-url", "origin"]);
        assert_eq!(asked, 2, "each checkout asked once");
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
                rev: None,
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
        assert!(out_of_files(&gate, || programme("new-name").problems(&gate)).is_ok());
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
        // A gate remembers the origins it read: a fresh one reads them again.
        let gate = Gate::new(2);
        let ghost = programme("ghost");
        let failed = out_of_files(&gate, || ghost.repos_of(&gate, &ghost.tickets["t01"]));
        assert!(
            matches!(&failed, Err(error) if error.is_out_of_files()),
            "the written name is never handed out as a directory: {failed:?}"
        );
        let failed = out_of_files(&gate, || programme("ghost").problems(&gate));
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
    fn a_hung_call_on_a_shortened_wall_cuts_the_gate_and_no_later_call_starts() {
        let repo = Path::new("/work/repo");
        let gate = Gate::new(2).budgeted(Duration::from_millis(200));
        let calls = std::cell::Cell::new(0);
        let hung = |wall| {
            calls.set(calls.get() + 1);
            let mut command = std::process::Command::new("sleep");
            command.arg("30");
            greenlift_core::procs::run_with_timeout(command, wall, None, None)
        };
        let error = run_git(&gate, repo, hung).expect_err("it hangs");
        assert!(error.is_out_of_time(), "{error}");
        assert!(gate.was_cut());
        let error = run_git(&gate, repo, hung).expect_err("spent");
        assert!(error.is_out_of_time(), "{error}");
        assert_eq!(calls.get(), 1, "a spent gate starts no process");
        assert!(answered(Err(error)).is_err(), "a cut is no answer");
    }

    #[test]
    fn a_spent_gate_starts_no_fetch() {
        let gate = Gate::new(1).budgeted(Duration::ZERO);
        let failure = fetch_origin(&gate, Path::new("/work/repo"), Duration::from_secs(1))
            .expect_err("spent");
        assert!(
            matches!(failure.kind, FetchFailureKind::OutOfTime),
            "{failure}"
        );
        assert!(gate.was_cut());
    }

    #[cfg(unix)]
    #[test]
    fn a_git_that_cannot_start_for_lack_of_descriptors_is_out_of_files() {
        let repo = Path::new("/work/repo");
        let emfile = |_| Err(RunError::Spawn(greenlift_core::procs::out_of_files_error()));
        let gate = Gate::new(1);
        let error = run_git(&gate, repo, emfile).expect_err("no process");
        assert!(error.is_out_of_files(), "{error}");
        assert_eq!(
            error.to_string(),
            "git failed in /work/repo: too many open files"
        );
        let tries = std::cell::Cell::new(0);
        let counted = |_| {
            tries.set(tries.get() + 1);
            Err(RunError::Spawn(greenlift_core::procs::out_of_files_error()))
        };
        assert!(run_git(&gate, repo, counted).is_err_and(|e| e.is_out_of_files()));
        assert_eq!(tries.get(), 2, "tried once more alone, then given up");
        let tries = std::cell::Cell::new(0);
        let then_starts = |_| {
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
        let other = |_| Err(RunError::Spawn(std::io::ErrorKind::NotFound.into()));
        let error = run_git(&gate, repo, other).expect_err("no process");
        assert!(matches!(error, ProgrammeError::Git { .. }), "{error}");
    }

    #[test]
    fn out_of_files_is_never_read_as_no_ref_an_unborn_head_or_no_programmes() {
        let repo = committed_repo("load-oof");
        let gate = Gate::new(4);
        out_of_files(&gate, || {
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
    fn a_file_gone_while_git_stands_is_a_removal_and_a_file_not_read_is_not() {
        let checkout = committed_repo("load-lost");
        let read = |kind: std::io::ErrorKind| ProgrammeError::Read {
            path: checkout.join("docs/programmes/p/t1.md"),
            cause: kind.into(),
        };
        let gone = read(std::io::ErrorKind::NotFound);
        let refused = read(std::io::ErrorKind::PermissionDenied);
        let no_files = ProgrammeError::OutOfFiles {
            repo: checkout.to_path_buf(),
            command: None,
        };
        assert!(lost_to_a_removal(&gone, &checkout));
        assert!(!lost_to_a_removal(&refused, &checkout));
        std::fs::remove_dir_all(checkout.join(".git")).expect("remove");
        assert!(lost_to_a_removal(&refused, &checkout));
        assert!(!lost_to_a_removal(&no_files, &checkout));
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
        // One permit: the git directory is read before the fetch takes it,
        // so nothing waits on a permit the fetch holds.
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
    fn the_default_branch_is_asked_in_one_git_call() {
        let repo = committed_repo("load-default-one-call");
        publish(&repo);
        git(
            &repo,
            &[
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/main",
            ],
        );
        let gate = Gate::new(4);
        let branch = origin_default(&gate, &repo)
            .expect("answered")
            .expect("a default branch");
        assert_eq!(branch.name, "origin/main");
        assert_eq!(branch.id.as_str(), printed(&repo, &["rev-parse", "HEAD"]));
        assert_eq!(gate.spawned(&["for-each-ref"]), 1);
        assert_eq!(gate.spawned(&["symbolic-ref"]), 0);
        assert_eq!(gate.spawned(&["rev-parse"]), 0);
    }

    /// `origin_default`'s name and commit, read through a fresh gate.
    fn default_of(repo: &Path) -> Option<(String, String)> {
        origin_default(&Gate::new(4), repo)
            .expect("answered")
            .map(|branch| (branch.name, branch.id.as_str().to_string()))
    }

    #[test]
    fn origin_head_counts_only_as_a_symbolic_ref_to_a_commit() {
        const HEAD_REF: &str = "refs/remotes/origin/HEAD";
        let repo = committed_repo("load-default-head");
        publish(&repo);
        let first = printed(&repo, &["rev-parse", "HEAD"]);
        git(&repo, &["commit", "-q", "--allow-empty", "-m", "second"]);
        let second = printed(&repo, &["rev-parse", "HEAD"]);
        let main = Some(("origin/main".to_string(), first));

        assert_eq!(default_of(&repo), main, "absent");
        git(&repo, &["update-ref", HEAD_REF, &second]);
        assert_eq!(default_of(&repo), main, "not symbolic");
        git(&repo, &["update-ref", "--no-deref", "-d", HEAD_REF]);
        git(
            &repo,
            &["symbolic-ref", HEAD_REF, "refs/remotes/origin/gone"],
        );
        assert_eq!(default_of(&repo), main, "dangling");
        git(&repo, &["update-ref", "refs/remotes/origin/trunk", &second]);
        git(
            &repo,
            &["symbolic-ref", HEAD_REF, "refs/remotes/origin/trunk"],
        );
        assert_eq!(
            default_of(&repo),
            Some(("origin/trunk".to_string(), second)),
            "a default branch other than main"
        );
    }

    #[test]
    fn a_ref_under_origin_main_is_not_origin_main() {
        let repo = committed_repo("load-default-under");
        git(
            &repo,
            &["update-ref", "refs/remotes/origin/main/topic", "HEAD"],
        );
        assert_eq!(default_of(&repo), None);
    }

    #[test]
    fn an_origin_main_that_is_a_tag_is_read_at_its_commit() {
        let repo = committed_repo("load-default-tag");
        git(&repo, &["tag", "-a", "-m", "v", "v1"]);
        let tag = printed(&repo, &["rev-parse", "refs/tags/v1"]);
        std::fs::create_dir_all(repo.join(".git/refs/remotes/origin")).expect("dir");
        std::fs::write(repo.join(".git/refs/remotes/origin/main"), tag).expect("ref");
        let commit = printed(&repo, &["rev-parse", "HEAD"]);
        assert_eq!(default_of(&repo), Some(("origin/main".to_string(), commit)));
    }

    #[test]
    fn a_ref_naming_a_missing_object_does_not_hide_the_default_branch() {
        let repo = committed_repo("load-default-missing");
        git(&repo, &["update-ref", "refs/remotes/origin/trunk", "HEAD"]);
        git(
            &repo,
            &[
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/trunk",
            ],
        );
        std::fs::write(
            repo.join(".git/refs/remotes/origin/main"),
            format!("{}\n", "1".repeat(40)),
        )
        .expect("a broken ref");
        let gate = Gate::new(4);
        let branch = origin_default(&gate, &repo)
            .expect("answered")
            .expect("a default branch");
        assert_eq!(branch.name, "origin/trunk");
        assert_eq!(gate.spawned(&["symbolic-ref"]), 1, "read one at a time");
    }

    #[test]
    fn a_common_directory_is_asked_once_and_not_answered_once_gone() {
        let repo = committed_repo("load-common-once");
        let outside = greenlift_core::test_support::short_temp_dir("load-common-gone");
        let dir = outside.join("linked");
        git(
            &repo,
            &["worktree", "add", "-q", "--detach", &dir.to_string_lossy()],
        );
        let gate = Gate::new(4);
        let first = git_common_dir(&gate, &dir).expect("common dir");
        let budgeted = gate.budgeted(Duration::from_secs(30));
        assert_eq!(git_common_dir(&budgeted, &dir).expect("again"), first);
        assert_eq!(gate.spawned(&["rev-parse"]), 1);
        assert_eq!(budgeted.spawned(&[]), 0);
        std::fs::remove_dir_all(&dir).expect("remove");
        assert!(git_common_dir(&gate, &dir).is_err());
    }

    #[test]
    fn a_hold_day_at_a_commit_id_is_logged_once() {
        let repo = committed_repo("load-hold-once");
        commit_file(&repo, "docs/programmes/p/map.md", "# P\n", "map");
        let held = ticket_text("First").replace(
            "blocked_by = []\n",
            "blocked_by = []\nheld_until = \"2999-01-01\"\n",
        );
        commit_file(&repo, TICKET_FILE, &held, "ticket");
        let gate = Gate::new(4);
        let programme = Programme::load_at(&gate, &repo, "p", "HEAD").expect("loaded");
        let today = chrono::NaiveDate::from_ymd_opt(2000, 1, 1).expect("a day");
        let day = || programme.hold_day(&gate, "t1", today).expect("a day");
        let first = day();
        assert_ne!(first, today, "the commit's day");
        assert_eq!(day(), first);
        assert_eq!(gate.spawned(&["log"]), 1);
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

    /// What `git <args>` prints in `dir`, trimmed.
    fn printed(dir: &Path, args: &[&str]) -> String {
        let out = greenlift_core::git::git_command(dir)
            .args(args)
            .output()
            .expect("git runs");
        assert!(out.status.success(), "git {args:?}");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn commit_file(repo: &Path, file: &str, text: &str, message: &str) {
        let path = repo.join(file);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        std::fs::write(path, text).expect("file");
        git(repo, &["add", "-A"]);
        git(repo, &["commit", "-q", "-m", message]);
    }

    fn ticket_text(name: &str) -> String {
        format!(
            "+++\ntype = \"research\"\nmode = \"afk\"\nstatus = \"open\"\nblocked_by = []\n+++\n\
             # {name}\n\n## Question\n\nWhich?\n"
        )
    }

    const TICKET_FILE: &str = "docs/programmes/p/t1.md";

    fn publish(repo: &Path) {
        git(repo, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    }

    /// A programme `p` that `origin/main` holds, with a branch that conflicts
    /// with it (`t1`), one behind it (`t2`) and one a commit ahead (`t3`).
    fn published_programme(name: &str) -> greenlift_core::test_support::TempDir {
        let repo = committed_repo(name);
        commit_file(&repo, "a.txt", "base", "base");
        git(&repo, &["branch", "prog/p/t2"]);
        git(&repo, &["checkout", "-q", "-b", "prog/p/t1"]);
        commit_file(&repo, "a.txt", "theirs", "theirs");
        git(&repo, &["checkout", "-q", "-b", "prog/p/t3", "prog/p/t2"]);
        commit_file(&repo, "c.txt", "c", "c");
        git(&repo, &["checkout", "-q", "-b", "trunk", "prog/p/t2"]);
        commit_file(&repo, "a.txt", "ours", "ours");
        commit_file(&repo, "docs/programmes/p/map.md", "# P\n", "map");
        commit_file(&repo, TICKET_FILE, &ticket_text("First"), "ticket");
        publish(&repo);
        repo
    }

    /// The programme as a listing and a load read it, with its branches.
    fn loaded(gate: &Gate, repo: &Path) -> (Programme, Vec<(String, bool)>) {
        let listed = programmes_of(gate, repo).expect("listed");
        assert!(listed.notes.is_empty(), "{:?}", listed.notes);
        let found = listed.found.first().expect("the programme");
        assert_eq!(found.source, Source::Ref("origin/main".to_string()));
        let programme = found.load(gate).expect("loaded");
        let mut heads: Vec<(String, bool)> = ref_heads(gate, repo, "p", None)
            .expect("heads")
            .into_iter()
            .map(|head| (head.ticket, head.merged))
            .collect();
        heads.sort();
        (programme, heads)
    }

    #[test]
    fn a_second_load_of_an_unchanged_repository_reads_no_object_again() {
        const READS_BY_ID: [&[&str]; 5] = [
            &["log", "--full-history"],
            &["ls-tree"],
            &["cat-file", "--batch"],
            &["merge-tree"],
            &["rev-list"],
        ];
        let repo = published_programme("load-memo-unchanged");
        let gate = Gate::new(4);
        let (_, first) = loaded(&gate, &repo);
        let counts = || READS_BY_ID.map(|read| gate.spawned(read));
        let after_first = counts();
        assert!(after_first.iter().all(|n| *n > 0), "{after_first:?}");
        let (programme, second) = loaded(&gate, &repo);
        assert_eq!(counts(), after_first);
        assert_eq!(second, first);
        assert_eq!(programme.tickets["t1"].name, "First");
    }

    #[test]
    fn a_new_commit_on_the_default_branch_is_loaded_by_the_same_gate() {
        let repo = published_programme("load-memo-moved");
        let gate = Gate::new(4);
        assert_eq!(loaded(&gate, &repo).0.tickets["t1"].name, "First");
        commit_file(&repo, TICKET_FILE, &ticket_text("Second"), "rename");
        publish(&repo);
        assert_eq!(loaded(&gate, &repo).0.tickets["t1"].name, "Second");
    }

    #[test]
    fn a_moved_branch_tip_changes_its_merged_answer() {
        let repo = published_programme("load-memo-tip");
        let gate = Gate::new(4);
        let merged = || {
            let only = BTreeSet::from(["t3".to_string()]);
            ref_heads(&gate, &repo, "p", Some(&only)).expect("heads")[0].merged
        };
        assert!(!merged());
        git(&repo, &["checkout", "-q", "prog/p/t3"]);
        git(&repo, &["rm", "-q", "c.txt"]);
        git(&repo, &["commit", "-q", "-m", "drop c"]);
        git(&repo, &["checkout", "-q", "trunk"]);
        assert!(merged(), "merging it now changes nothing");
    }

    #[test]
    fn a_spent_budget_starts_no_git_and_returns_no_standing() {
        let repo = published_programme("load-budget-spent");
        let (programme, _) = loaded(&Gate::new(4), &repo);
        let spent = Gate::new(4).budgeted(Duration::ZERO);
        let read = programme.standings(&spent, None, &Waits::default(), 0);
        assert!(
            matches!(&read, Err(error) if error.is_out_of_time()),
            "{read:?}"
        );
        assert_eq!(spent.spawned(&[]), 0);
    }

    #[test]
    fn a_missing_object_is_asked_again_and_answers_once_it_exists() {
        let repo = committed_repo("load-memo-missing");
        let gate = Gate::new(4);
        let absent = |file: &str| {
            std::fs::write(repo.join(file), file).expect("file");
            ObjectId::parse(&printed(&repo, &["hash-object", file])).expect("an id")
        };
        let write = |file: &str| printed(&repo, &["hash-object", "-w", file]);

        let id = absent("plain");
        let args = ["cat-file", "blob", id.as_str()];
        let read = || git_objects(&gate, &repo, &[&id], &args, None);
        assert!(read().is_err());
        write("plain");
        assert_eq!(read().expect("the object is there"), "plain");
        assert_eq!(gate.spawned(&args), 2);

        let id = absent("batched");
        let read = || {
            let input = format!("{}\n", id.as_str());
            let args = ["cat-file", "--batch"];
            git_objects(&gate, &repo, &[&id], &args, Some(input)).expect("exit 0")
        };
        assert_eq!(batch_contents(&read()), [None]);
        write("batched");
        assert_eq!(batch_contents(&read()), [Some("batched".to_string())]);
        assert_eq!(gate.spawned(&["cat-file", "--batch"]), 2);
    }

    #[test]
    fn only_a_full_hex_id_is_an_object_id() {
        for id in ["a".repeat(40), "0F".repeat(32)] {
            assert!(ObjectId::parse(&format!("{id}\n")).is_some(), "{id}");
        }
        for other in ["HEAD", "origin/main", "abc1234", &"g".repeat(40)] {
            assert!(ObjectId::parse(other).is_none(), "{other}");
        }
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
        let ready = super::super::frontier::ready_with_waits(
            &Gate::new(4),
            vec![found("held"), found("lifted")],
            Vec::new(),
            None,
            &Default::default(),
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
        let ready = super::super::frontier::ready_with_waits(
            &Gate::new(4),
            vec![
                found("handed", Source::Ref("HEAD".to_string())),
                found("plain", Source::WorkingTree),
            ],
            Vec::new(),
            None,
            &Default::default(),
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
        assert_eq!(locks_under(&local.join(".git")), Vec::<PathBuf>::new());
    }

    #[test]
    fn a_fetch_the_budget_cuts_short_names_the_locks_it_left() {
        let scratch = greenlift_core::test_support::short_temp_dir("fetch-budget-cut");
        let upstream = scratch.join("upstream");
        let local = scratch.join("local");
        for repo in [&upstream, &local] {
            std::fs::create_dir_all(repo).expect("dir");
            git(repo, &["init", "-q"]);
            git(repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
        }
        let url = upstream.to_str().expect("utf8");
        git(&local, &["remote", "add", "origin", url]);
        let held = local.join(".git").join("refs").join("held.lock");
        let pack = format!("touch '{}'; sleep 60; git-upload-pack", held.display());
        git(&local, &["config", "remote.origin.uploadpack", &pack]);
        // The backstop is 30 s; the budget, 5 s, shortens it, and leaves the
        // git directory's read and upload-pack's `touch` time on a loaded host.
        let gate = Gate::new(4).budgeted(Duration::from_secs(5));
        let started = std::time::Instant::now();
        let failure = fetch_origin(&gate, &local, Duration::from_secs(30)).expect_err("it hangs");
        assert!(
            matches!(failure.kind, FetchFailureKind::CutShort(after) if after <= Duration::from_secs(5)),
            "{failure}"
        );
        assert!(gate.was_cut());
        assert!(failure.is_cut());
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "{:?}",
            started.elapsed()
        );
        let held = std::fs::canonicalize(&held).expect("the lock was left");
        let named: Vec<PathBuf> = failure
            .locks
            .iter()
            .filter_map(|lock| std::fs::canonicalize(lock).ok())
            .collect();
        assert_eq!(named, vec![held], "{failure}");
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

    /// A gate of `limit` whose git processes `probe` sees start.
    fn probed(
        limit: usize,
        probe: impl Fn(&Path, &[&str]) -> Result<Running, RunError> + Send + Sync + 'static,
    ) -> Gate {
        let mut gate = Gate::new(limit);
        gate.on_spawn = Some(OnSpawn(Arc::new(probe)));
        gate
    }

    /// Waits up to 30 s for `done`.
    fn wait_until(done: impl Fn() -> bool) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while !done() {
            assert!(std::time::Instant::now() < deadline, "never happened");
            std::thread::yield_now();
        }
    }

    #[test]
    fn two_origins_are_read_together_and_reported_in_path_order() {
        let root = greenlift_core::test_support::short_temp_dir("origins-together");
        for name in ["a", "c"] {
            checkout_at(&root, name, Some(&format!("git@host:o/{name}-origin.git")));
        }
        for name in ["b", "d"] {
            append_config(&checkout_at(&root, name, None), "[oops\n");
        }
        let started = AtomicUsize::new(0);
        // `a` answers last: it waits until the three others have started.
        let gate = probed(4, move |repo, _| {
            started.fetch_add(1, Ordering::SeqCst);
            if repo.ends_with("a") {
                wait_until(|| started.load(Ordering::SeqCst) == 4);
            }
            Ok(None)
        });
        let origins = read_origins(&gate, &root).expect("origins");
        let dirs: Vec<&str> = origins.found.iter().map(|(dir, _)| dir.as_str()).collect();
        assert_eq!(dirs, ["a", "c"]);
        assert_eq!(origins.unread.len(), 2, "{:?}", origins.unread);
        for (line, name) in origins.unread.iter().zip(["b", "d"]) {
            let path = root.join(name).display().to_string();
            let start = format!("could not read the origin of {path}:");
            assert!(line.starts_with(&start), "{line}");
        }
    }

    #[test]
    fn the_first_failing_paths_origin_error_is_returned() {
        let root = greenlift_core::test_support::short_temp_dir("origins-error");
        for name in ["a", "b", "c"] {
            checkout_at(&root, name, None);
        }
        let later_failed = AtomicBool::new(false);
        // `c` fails before `b` does.
        let gate = probed(4, move |repo, _| {
            if repo.ends_with("b") {
                wait_until(|| later_failed.load(Ordering::SeqCst));
            } else if repo.ends_with("c") {
                later_failed.store(true, Ordering::SeqCst);
            } else {
                return Ok(None);
            }
            Err(RunError::Spawn(std::io::ErrorKind::NotFound.into()))
        });
        let error = read_origins(&gate, &root).map(drop).expect_err("fails");
        assert!(
            matches!(&error, ProgrammeError::Git { repo, .. } if repo.ends_with("b")),
            "{error}"
        );
    }

    #[test]
    fn no_further_checkout_is_taken_once_an_origin_error_is_back() {
        let root = greenlift_core::test_support::short_temp_dir("origins-stop");
        for n in 10..30 {
            std::fs::create_dir_all(root.join(format!("r{n}/.git"))).expect("dir");
        }
        let gate = probed(16, |_, _| {
            Err(RunError::Spawn(std::io::ErrorKind::NotFound.into()))
        });
        let error = read_origins(&gate, &root).map(drop).expect_err("fails");
        assert!(
            matches!(&error, ProgrammeError::Git { repo, .. } if repo.ends_with("r10")),
            "{error}"
        );
        // One read for each of the 8 threads at most.
        let started = gate.spawned(&["--git-dir=.git"]);
        assert!((1..=8).contains(&started), "{started}");
    }

    /// A checkout at `root/name` whose `git remote get-url` hangs: its
    /// config is a FIFO no one writes, so a real git blocks reading it.
    #[cfg(unix)]
    fn hung_checkout_at(root: &Path, name: &str) -> PathBuf {
        let checkout = checkout_at(root, name, None);
        let config = checkout.join(".git/config");
        std::fs::remove_file(&config).expect("config");
        let made = std::process::Command::new("mkfifo")
            .arg(&config)
            .status()
            .expect("mkfifo");
        assert!(made.success());
        checkout
    }

    #[cfg(unix)]
    fn canonical(path: &Path) -> PathBuf {
        std::fs::canonicalize(path).expect("canonical")
    }

    #[cfg(unix)]
    #[test]
    fn hung_origin_reads_share_one_wall_across_resolutions() {
        let root = greenlift_core::test_support::short_temp_dir("origins-one-wall");
        checkout_at(&root, "a", Some("git@host:o/a-origin.git"));
        // One permit: unbounded, the hung reads would run one after the
        // other, 30 s each, for each of the three names.
        let gate = Gate::new(1);
        // `a` is read before any hung checkout exists, under the default
        // wall. Read beside them, a hung read that took the one permit first
        // would spend the wall and leave `a` not read (seen on Ubuntu CI).
        read_origins(&gate, &root).expect("origins");
        let hung: Vec<PathBuf> = ["h1", "h2", "h3"]
            .iter()
            .map(|name| canonical(&hung_checkout_at(&root, name)))
            .collect();
        // `a`'s read counts against this wall, and a hung read is timed out
        // only when it starts with half the wall left: 4 s leaves `a` 2 s.
        gate.set_origin_reads_wall(Duration::from_secs(4));
        let started = std::time::Instant::now();
        for name in ["x", "y", "z"] {
            let why = checkout_named(&gate, &root, name).expect_err("unsure");
            assert!(why.contains("could not") || why.contains("git"), "{why}");
        }
        let elapsed = started.elapsed();
        assert!(elapsed < Duration::from_secs(15), "{elapsed:?}");
        let unread = gate.origins_unread();
        assert!(!unread.timed_out.is_empty(), "{unread:?}");
        for path in unread.timed_out.iter().chain(&unread.not_read) {
            assert!(hung.contains(path), "{path:?}");
        }
        // Each checkout was asked once at most, over the three names.
        assert!(gate.spawned(&["--git-dir=.git"]) <= 4);
    }

    #[cfg(unix)]
    #[test]
    fn a_checkout_unseen_once_the_wall_is_spent_is_not_started() {
        let first = greenlift_core::test_support::short_temp_dir("origins-spent-a");
        hung_checkout_at(&first, "h");
        let gate = Gate::new(2);
        gate.set_origin_reads_wall(Duration::from_secs(1));
        read_origins(&gate, &first).map(drop).expect_err("it hangs");
        let second = greenlift_core::test_support::short_temp_dir("origins-spent-b");
        let healthy = checkout_at(&second, "b", Some("git@host:o/b.git"));
        // A gate made from it draws on the same wall.
        let pass = gate.budgeted(Duration::from_secs(60));
        let error = read_origins(&pass, &second).map(drop).expect_err("spent");
        let first = canonical(&first.join("h"));
        let expected = format!(
            "not read: the 1 s the origin reads of one command share were used up; {} timed out; \
             to see why (Ctrl-C if it hangs), run: git --git-dir={}/.git remote get-url origin",
            first.display(),
            first.display()
        );
        assert!(error.to_string().contains(&expected), "{error}");
        assert_eq!(gate.spawned(&["--git-dir=.git"]), 1);
        assert_eq!(
            gate.origins_unread(),
            OriginsUnread {
                timed_out: vec![first],
                not_read: vec![canonical(&healthy)],
            }
        );
    }

    /// The origin wall, tighter than a gate's own short budget, is the
    /// read's limit: its timeout is no cut of the gate.
    #[cfg(unix)]
    #[test]
    fn a_timeout_the_origin_wall_set_is_not_a_cut_of_the_gate() {
        let root = greenlift_core::test_support::short_temp_dir("origins-tighter");
        let hung = hung_checkout_at(&root, "h");
        let gate = Gate::new(2);
        gate.set_origin_reads_wall(Duration::from_secs(1));
        let pass = gate.budgeted(Duration::from_secs(5));
        let error = read_origins(&pass, &root).map(drop).expect_err("it hangs");
        assert!(!error.is_out_of_time(), "{error}");
        assert!(!pass.was_cut());
        assert_eq!(gate.origins_unread().timed_out, [canonical(&hung)]);
        // Remembered: a second resolution starts no git.
        read_origins(&pass, &root)
            .map(drop)
            .expect_err("remembered");
        assert_eq!(pass.spawned(&["--git-dir=.git"]), 1);
    }

    /// A read that starts with under half the shared wall left and times out
    /// says little about its checkout: it is listed as not read.
    #[cfg(unix)]
    #[test]
    fn a_timeout_cut_short_by_the_shared_wall_is_listed_as_not_read() {
        let slow = greenlift_core::test_support::short_temp_dir("origins-short-a");
        checkout_at(&slow, "a", Some("git@host:o/a.git"));
        let gate = Gate::new(2);
        read_origins(&gate, &slow).expect("origins");
        // As if the healthy read had taken 1.5 s of a 2 s wall.
        gate.set_origin_reads_wall(Duration::from_secs(2));
        gate.set_origin_reads_spent(Duration::from_millis(1500));
        let late = greenlift_core::test_support::short_temp_dir("origins-short-h");
        let hung = hung_checkout_at(&late, "h");
        read_origins(&gate, &late).map(drop).expect_err("it hangs");
        let unread = gate.origins_unread();
        assert_eq!(unread.timed_out, Vec::<PathBuf>::new());
        assert_eq!(unread.not_read, [canonical(&hung)]);
        assert_eq!(gate.spawned(&["--git-dir=.git"]), 2);
    }

    #[cfg(unix)]
    #[test]
    fn an_inherited_unread_checkout_under_a_symlinked_root_starts_no_git() {
        let dir = greenlift_core::test_support::short_temp_dir("origins-inherited");
        let real = dir.join("real");
        checkout_at(&real, "a", Some("git@host:o/a-origin.git"));
        let hung = checkout_at(&real, "h", Some("git@host:o/h-origin.git"));
        let root = dir.join("link");
        std::os::unix::fs::symlink(&real, &root).expect("symlink");
        let gate = Gate::new(2);
        let hung = canonical(&hung);
        gate.inherit_unread(OriginsUnread {
            timed_out: vec![hung.clone()],
            not_read: Vec::new(),
        });
        let why = checkout_named(&gate, &root, "a-origin").expect_err("unsure");
        let expected = format!(
            "not read: the drive pass could not read this origin; to see why \
             (Ctrl-C if it hangs), run: git --git-dir={}/.git remote get-url origin",
            hung.display()
        );
        assert!(why.contains(&expected), "{why}");
        // `a` is before it and read; nothing starts at `h`.
        assert_eq!(gate.spawned(&["--git-dir=.git"]), 1);
        assert_eq!(gate.origins_unread(), OriginsUnread::default());
        assert_eq!(checkout_named(&gate, &root, "a").as_deref(), Ok("a"));
    }

    #[test]
    fn a_checkout_the_pass_left_unread_is_told_what_timed_out() {
        let root = greenlift_core::test_support::short_temp_dir("origins-left");
        let left = checkout_at(&root, "b", Some("git@host:o/b-origin.git"));
        let left_key = std::fs::canonicalize(&left).expect("canonical");
        let gate = Gate::new(2);
        let first = PathBuf::from("/r/h");
        // Quoted on Windows, where the joined path holds a backslash.
        let shown = shell_quote(&first.join(".git").display().to_string());
        gate.inherit_unread(OriginsUnread {
            timed_out: vec![first],
            not_read: vec![left_key.clone()],
        });
        let why = checkout_named(&gate, &root, "b-origin").expect_err("unsure");
        assert!(
            why.contains("this origin; /r/h timed out; to see why"),
            "{why}"
        );
        assert!(
            why.contains(&format!("git --git-dir={shown} remote get-url origin")),
            "{why}"
        );
        gate.inherit_unread(OriginsUnread {
            timed_out: Vec::new(),
            not_read: vec![left_key.clone()],
        });
        let why = checkout_named(&gate, &root, "b-origin").expect_err("unsure");
        // Nothing timed out: the first not read, as the drive line offers.
        let own = shell_quote(&left_key.join(".git").display().to_string());
        assert!(
            why.contains(&format!(
                "this origin; slow origin reads used up the time they share; \
                 to see why (Ctrl-C if it hangs), run: git --git-dir={own} remote get-url origin"
            )),
            "{why}"
        );
        assert!(!why.contains("run again"), "{why}");
        // Nothing timed out and another checkout is offered: the same cause, for any not-read checkout.
        gate.inherit_unread(OriginsUnread {
            timed_out: Vec::new(),
            not_read: vec![PathBuf::from("/r/a"), left_key.clone()],
        });
        let why = checkout_named(&gate, &root, "b-origin").expect_err("unsure");
        assert!(
            why.contains("this origin; slow origin reads used up the time they share; to see why"),
            "{why}"
        );
        // A timed-out path that cannot be copied: escaped, one line, no command.
        gate.inherit_unread(OriginsUnread {
            timed_out: vec![PathBuf::from("/r/h\n\u{1b}")],
            not_read: vec![left_key.clone()],
        });
        let why = checkout_named(&gate, &root, "b-origin").expect_err("unsure");
        assert!(
            why.ends_with("could not read this origin; /r/h\\n\\u{1b} timed out"),
            "{why}"
        );
        assert!(!why.contains('\n') && !why.contains('\u{1b}'), "{why}");
        assert_eq!(gate.spawned(&["--git-dir=.git"]), 0);
    }

    /// Left not read with nothing timed out, or timed out itself: no command can
    /// be copied for its path. Windows refuses such a name.
    #[cfg(unix)]
    #[test]
    fn an_unread_checkout_whose_path_cannot_be_copied_is_offered_no_command() {
        let root = greenlift_core::test_support::short_temp_dir("origins-odd");
        let odd = checkout_at(&root, "b\n\u{1b}", Some("git@host:o/b-origin.git"));
        let key = canonical(&odd);
        let not_read = OriginsUnread {
            timed_out: Vec::new(),
            not_read: vec![key.clone()],
        };
        let timed_out = OriginsUnread {
            timed_out: vec![key],
            not_read: Vec::new(),
        };
        let slow = "this origin; slow origin reads used up the time they share";
        for (unread, end) in [
            (not_read, slow),
            (timed_out, "the drive pass could not read this origin"),
        ] {
            let gate = Gate::new(2);
            gate.inherit_unread(unread);
            let why = checkout_named(&gate, &root, "b-origin").expect_err("unsure");
            assert!(why.ends_with(end), "{why}");
            assert!(why.contains(r"/b\n\u{1b}: not read"), "{why}");
            assert!(!why.contains(char::is_control), "{why}");
            assert!(!why.contains("run: git"), "{why}");
            assert_eq!(gate.spawned(&[]), 0);
        }
    }

    #[test]
    fn the_git_error_prefix_escapes_control_characters() {
        let error = ProgrammeError::Git {
            repo: PathBuf::from("/r/a\n\u{1b}"),
            detail: "x".into(),
        };
        assert_eq!(error.to_string(), r"git failed in /r/a\n\u{1b}: x");
    }

    /// The inherited text, not the spent-wall one, once this gate's own wall
    /// is used up; the inherited checkout joins neither of its sets.
    #[test]
    fn an_inherited_checkout_past_the_spent_wall_keeps_the_inherited_text() {
        let root = greenlift_core::test_support::short_temp_dir("origins-inh-spent");
        let left = checkout_at(&root, "b", Some("git@host:o/b-origin.git"));
        let left_key = std::fs::canonicalize(&left).expect("canonical");
        let gate = Gate::new(2);
        gate.set_origin_reads_wall(Duration::from_secs(2));
        gate.set_origin_reads_spent(Duration::from_secs(2));
        gate.inherit_unread(OriginsUnread {
            timed_out: vec![left_key],
            not_read: Vec::new(),
        });
        let why = checkout_named(&gate, &root, "b-origin").expect_err("unsure");
        assert!(
            why.contains("the drive pass could not read this origin"),
            "{why}"
        );
        assert!(!why.contains("used up"), "{why}");
        assert_eq!(gate.origins_unread(), OriginsUnread::default());
        assert_eq!(gate.spawned(&["--git-dir=.git"]), 0);
    }

    /// The identity read a claim or launch makes on an external primary.
    #[test]
    fn the_shared_key_refuses_a_timed_out_checkout_and_reads_a_not_read_one() {
        let root = greenlift_core::test_support::short_temp_dir("origins-identity");
        let checkout = checkout_at(&root, "h", Some("git@host:o/h.git"));
        let key = std::fs::canonicalize(&checkout).expect("canonical");
        let gate = Gate::new(2);
        gate.inherit_unread(OriginsUnread {
            timed_out: vec![key.clone()],
            not_read: Vec::new(),
        });
        let error = shared_repo_key_at(&gate, &checkout).expect_err("unread");
        assert!(
            error.to_string().contains("the drive pass could not read"),
            "{error}"
        );
        assert_eq!(gate.spawned(&["remote", "get-url"]), 0);
        gate.inherit_unread(OriginsUnread {
            timed_out: Vec::new(),
            not_read: vec![key],
        });
        assert!(shared_repo_key_at(&gate, &checkout)
            .expect("read")
            .is_some());
        assert_eq!(gate.spawned(&["remote", "get-url"]), 1);
    }

    #[test]
    fn a_checkout_is_asked_once_by_concurrent_resolutions() {
        let root = greenlift_core::test_support::short_temp_dir("origins-once");
        checkout_at(&root, "a", Some("git@host:o/a-origin.git"));
        // The read is slow, so the second resolution finds it under way.
        let asked = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&asked);
        let gate = probed(4, move |_, _| {
            counted.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(300));
            Ok(None)
        });
        let left = gate.budgeted(Duration::from_secs(60));
        let right = gate.budgeted(Duration::from_secs(60));
        std::thread::scope(|scope| {
            let one = scope.spawn(|| read_origins(&left, &root).expect("origins").found);
            let two = scope.spawn(|| read_origins(&right, &root).expect("origins").found);
            for found in [one.join().expect("one"), two.join().expect("two")] {
                assert_eq!(found, [("a".to_string(), "a-origin".to_string())]);
            }
        });
        read_origins(&gate, &root).expect("origins");
        assert_eq!(asked.load(Ordering::SeqCst), 1);
    }

    /// A hung checkout under one permit: the waiter holds no permit while the
    /// first read runs, or the two would deadlock.
    #[cfg(unix)]
    #[test]
    fn a_hung_checkout_is_asked_once_by_concurrent_resolutions_on_one_permit() {
        let root = greenlift_core::test_support::short_temp_dir("origins-once-hung");
        hung_checkout_at(&root, "h");
        let asked = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&asked);
        let gate = probed(1, move |_, _| {
            counted.fetch_add(1, Ordering::SeqCst);
            Ok(None)
        });
        gate.set_origin_reads_wall(Duration::from_secs(2));
        let left = gate.budgeted(Duration::from_secs(60));
        let right = gate.budgeted(Duration::from_secs(60));
        let started = std::time::Instant::now();
        std::thread::scope(|scope| {
            let one = scope.spawn(|| read_origins(&left, &root).map(drop));
            let two = scope.spawn(|| read_origins(&right, &root).map(drop));
            assert!(one.join().expect("one").is_err());
            assert!(two.join().expect("two").is_err());
        });
        assert!(started.elapsed() < Duration::from_secs(15));
        assert_eq!(asked.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_read_with_no_answer_is_asked_again() {
        let root = greenlift_core::test_support::short_temp_dir("origins-again");
        checkout_at(&root, "a", Some("git@host:o/a-origin.git"));
        let failed = AtomicBool::new(false);
        let gate = probed(4, move |_, _| {
            if failed.swap(true, Ordering::SeqCst) {
                Ok(None)
            } else {
                Err(RunError::Spawn(std::io::ErrorKind::NotFound.into()))
            }
        });
        read_origins(&gate, &root)
            .map(drop)
            .expect_err("spawn fails");
        // A cut by a gate's own budget leaves no answer either.
        let cut = gate.budgeted(Duration::ZERO);
        let error = read_origins(&cut, &root).map(drop).expect_err("cut");
        assert!(error.is_out_of_time(), "{error}");
        let origins = read_origins(&gate, &root).expect("origins");
        assert_eq!(origins.found.len(), 1);
        assert_eq!(gate.spawned(&["--git-dir=.git"]), 2);
        assert_eq!(gate.origins_unread(), OriginsUnread::default());
    }

    /// Says that a `status` ended, when dropped.
    struct StatusEnd(Arc<AtomicBool>);

    impl Drop for StatusEnd {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    fn located(repo: &Path, checkout: &Path) -> Located {
        Located {
            checkout: checkout.to_path_buf(),
            repo: repo.to_path_buf(),
            slug: "p".into(),
            dir: checkout.join("docs/programmes/p"),
        }
    }

    #[test]
    fn resolve_reads_origin_and_status_together_and_head_after_status() {
        let repo = published_programme("resolve-together");
        let origin_started = AtomicBool::new(false);
        let status_started = AtomicBool::new(false);
        let status_ended = Arc::new(AtomicBool::new(false));
        let head_early = Arc::new(AtomicBool::new(false));
        let early = Arc::clone(&head_early);
        let gate = probed(4, move |_, args| match args.first() {
            Some(&"for-each-ref") => {
                origin_started.store(true, Ordering::SeqCst);
                wait_until(|| status_started.load(Ordering::SeqCst));
                Ok(None)
            }
            Some(&"status") => {
                status_started.store(true, Ordering::SeqCst);
                wait_until(|| origin_started.load(Ordering::SeqCst));
                let end = StatusEnd(Arc::clone(&status_ended));
                Ok(Some(Box::new(end) as Box<dyn std::any::Any>))
            }
            Some(&"rev-parse") if args.last() == Some(&"HEAD") => {
                if !status_ended.load(Ordering::SeqCst) {
                    early.store(true, Ordering::SeqCst);
                }
                Ok(None)
            }
            _ => Ok(None),
        });
        let resolved = resolve(&gate, &located(&repo, &repo)).expect("resolved");
        assert_eq!(
            resolved.found.source,
            Source::Ref("origin/main".to_string())
        );
        assert!(resolved.notes.is_empty() && resolved.set_aside.is_none());
        assert_eq!(gate.spawned(&["rev-parse", "-q", "--verify", "HEAD"]), 1);
        assert!(!head_early.load(Ordering::SeqCst));
    }

    #[test]
    fn resolve_says_origins_error_before_the_checkouts() {
        let repo = published_programme("resolve-error");
        let linked = greenlift_core::test_support::short_temp_dir("resolve-error-linked");
        let checkout = linked.join("tree");
        let path = checkout.to_str().expect("utf-8");
        git(&repo, &["worktree", "add", "-q", path, "prog/p/t2"]);
        let gate = Gate::new(4);
        let failed = out_of_files(&gate, || {
            resolve(&gate, &located(&repo, &checkout)).map(drop)
        });
        assert!(
            matches!(&failed, Err(ProgrammeError::OutOfFiles { repo: at, .. }) if *at == *repo),
            "{failed:?}"
        );
    }
}
