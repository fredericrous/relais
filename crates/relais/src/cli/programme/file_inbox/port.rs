//! What `file-inbox` asks of the repository and the forge, and the adapter
//! that answers with `git` and `gh` processes. Every child has a null stdin,
//! its own process group (so Ctrl-C does not kill a commit), no prompt and a
//! deadline.

use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use greenlift_core::git::git_command;
use greenlift_core::procs::{self, Ended};
use greenlift_programme::programme::ids::{self, id_state, IdState, Landed, Request, Reserved};
use greenlift_programme::programme::model::MapStatus;
use greenlift_programme::programme::parse::parse_map;

/// The session marker of a reservation this verb made: only such a
/// reservation may be taken over by a later run.
pub(super) const SESSION_PREFIX: &str = "file-inbox:";

const BRANCH_PREFIX: &str = "chore/file-inbox-";
const LOCAL_DEADLINE: Duration = Duration::from_secs(120);
/// A commit and a push run the repository's hooks, which may run its gates.
const COMMIT_DEADLINE: Duration = Duration::from_secs(600);
const PUSH_DEADLINE: Duration = Duration::from_secs(1800);
const GH_DEADLINE: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MapState {
    Open,
    Closed,
    Missing,
}

/// What the repository already holds under a name slug.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Held {
    /// A committed ticket `<id>-<name slug>`.
    Ticket { stem: String, body: String },
    /// An open reservation whose ticket no commit holds.
    Reservation {
        pair: String,
        name: String,
        session: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Published {
    PullRequest(String),
    /// The branch is pushed to a remote `gh` does not serve.
    PushedOnly {
        branch: String,
    },
}

/// Why the repository or the forge gave no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PortError(pub(super) String);

impl std::fmt::Display for PortError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PortError {}

pub(super) trait InboxPort {
    /// Fetches the branches and the reservations of `slugs`.
    fn refresh(&mut self, slugs: &BTreeSet<String>) -> Result<(), PortError>;
    fn map_state(&self, slug: &str) -> Result<MapState, PortError>;
    fn held(&self, slug: &str, name_slug: &str) -> Result<Vec<Held>, PortError>;
    fn reserve(
        &mut self,
        slug: &str,
        name_slug: &str,
        name: &str,
    ) -> Result<Reserved, ids::Failure>;
    /// Writes and commits one ticket in the inbox worktree.
    fn commit_ticket(&mut self, slug: &str, stem: &str, text: &str) -> Result<(), PortError>;
    /// The inbox worktree's branch, when it holds commits to publish.
    fn pending_branch(&self) -> Result<Option<String>, PortError>;
    fn publish(&mut self) -> Result<Published, PortError>;
}

pub(super) struct GitInboxPort {
    pub(super) repo: PathBuf,
    pub(super) common_dir: PathBuf,
    pub(super) worktree: PathBuf,
    pub(super) remote: String,
    pub(super) session8: String,
    pub(super) date: String,
    pub(super) allocate: Allocate,
}

/// The allocator's `reserve`, holding the generators it draws from.
pub(super) type Allocate = Box<dyn FnMut(&Request<'_>) -> Result<Reserved, ids::Failure>>;

struct Finished {
    success: bool,
    stdout: String,
    stderr: String,
}

fn drain(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            // A failed read leaves what arrived; the exit status still decides.
            let _ = pipe.read_to_end(&mut bytes);
        }
        bytes
    })
}

fn run(mut command: Command, what: &str, deadline: Duration) -> Result<Finished, PortError> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GH_PROMPT_DISABLED", "1")
        .env("NO_COLOR", "1");
    procs::own_process_group(&mut command);
    let mut child = command
        .spawn()
        .map_err(|error| PortError(format!("cannot run {what}: {error}")))?;
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    // Kills the child's whole group on every path, so both pipes close.
    let supervised = procs::wait_for_exit(&mut child, deadline, None)
        .map_err(|error| PortError(format!("waiting for {what} failed: {error}")))?;
    let text = |reader: std::thread::JoinHandle<Vec<u8>>| {
        reader
            .join()
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .map_err(|_| PortError(format!("reading the output of {what} failed")))
    };
    let stdout = text(stdout)?;
    let stderr = text(stderr)?;
    let Ended::Exited(code) = supervised.ended else {
        return Err(PortError(format!("{what} did not finish: {stderr}")));
    };
    Ok(Finished {
        success: code == 0,
        stdout,
        stderr,
    })
}

fn checked(command: Command, what: &str, deadline: Duration) -> Result<String, PortError> {
    let done = run(command, what, deadline)?;
    if done.success {
        Ok(done.stdout)
    } else {
        Err(PortError(format!("{what} failed: {}", done.stderr.trim())))
    }
}

fn git(dir: &Path, args: &[&str], deadline: Duration) -> Result<String, PortError> {
    let mut command = git_command(dir);
    command.args(args);
    let verb = args.first().copied().unwrap_or_default();
    checked(command, &format!("git {verb}"), deadline)
}

/// The output of a git query whose failure means "there is none".
fn query(dir: &Path, args: &[&str]) -> Option<String> {
    git(dir, args, LOCAL_DEADLINE).ok()
}

/// Whether `stem` is `<id>-<name_slug>`, the id a word pair or a numbered one.
fn is_stem_of(stem: &str, name_slug: &str) -> bool {
    let Some(id) = stem
        .strip_suffix(name_slug)
        .and_then(|head| head.strip_suffix('-'))
    else {
        return false;
    };
    let letters = |word: &str| !word.is_empty() && word.chars().all(|ch| ch.is_ascii_lowercase());
    match id.split_once('-') {
        Some((adjective, noun)) => letters(adjective) && letters(noun),
        None => {
            let digits = id.trim_start_matches(|ch: char| ch.is_ascii_lowercase());
            digits.len() < id.len()
                && !digits.is_empty()
                && digits.chars().all(|ch| ch.is_ascii_digit())
        }
    }
}

fn ticket_path(slug: &str, stem: &str) -> String {
    format!("docs/programmes/{slug}/{stem}.md")
}

fn ssh_command() -> String {
    let mut command = std::env::var("GIT_SSH_COMMAND")
        .ok()
        .filter(|text| !text.trim().is_empty())
        .unwrap_or_else(|| "ssh".to_string());
    for (name, option) in [
        ("BatchMode", " -o BatchMode=yes"),
        ("ConnectTimeout", " -o ConnectTimeout=15"),
    ] {
        if !command.contains(name) {
            command.push_str(option);
        }
    }
    command
}

impl GitInboxPort {
    /// `<remote>/HEAD`'s target, else `<remote>/main`, else `<remote>/master`.
    fn default_branch(&self) -> Option<String> {
        let head = query(
            &self.repo,
            &[
                "symbolic-ref",
                "-q",
                "--short",
                &format!("refs/remotes/{}/HEAD", self.remote),
            ],
        )
        .map(|name| name.trim().to_string());
        head.into_iter()
            .chain([
                format!("{}/main", self.remote),
                format!("{}/master", self.remote),
            ])
            .find(|name| {
                let reference = format!("refs/remotes/{name}");
                query(&self.repo, &["rev-parse", "-q", "--verify", &reference]).is_some()
            })
    }

    fn show(&self, reference: &str, path: &str) -> Option<String> {
        query(&self.repo, &["show", &format!("{reference}:{path}")])
    }

    /// The tickets `<id>-<name_slug>` of `slug` committed at `reference`.
    fn tickets_at(&self, reference: &str, slug: &str, name_slug: &str) -> Vec<Held> {
        let directory = format!("docs/programmes/{slug}/");
        let Some(listing) = query(
            &self.repo,
            &[
                "ls-tree",
                "--name-only",
                "--full-name",
                reference,
                &directory,
            ],
        ) else {
            return Vec::new();
        };
        listing
            .lines()
            .filter_map(|path| path.strip_prefix(directory.as_str())?.strip_suffix(".md"))
            .filter(|stem| is_stem_of(stem, name_slug))
            .filter_map(|stem| {
                let body = self.show(reference, &ticket_path(slug, stem))?;
                Some(Held::Ticket {
                    stem: stem.to_string(),
                    body,
                })
            })
            .collect()
    }

    /// The branch checked out in the inbox worktree, once it is known to be
    /// a worktree of this repository.
    fn worktree_branch(&self) -> Result<String, PortError> {
        let theirs = git(
            &self.worktree,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            LOCAL_DEADLINE,
        )?;
        let same = std::fs::canonicalize(theirs.trim()).ok()
            == std::fs::canonicalize(&self.common_dir).ok();
        if !same {
            return Err(PortError(format!(
                "{} is not a worktree of this repository",
                self.worktree.display()
            )));
        }
        git(
            &self.worktree,
            &["symbolic-ref", "--short", "HEAD"],
            LOCAL_DEADLINE,
        )
        .map(|name| name.trim().to_string())
    }

    fn branch_exists(&self, branch: &str) -> bool {
        [
            format!("refs/heads/{branch}"),
            format!("refs/remotes/{}/{branch}", self.remote),
        ]
        .iter()
        .any(|reference| query(&self.repo, &["rev-parse", "-q", "--verify", reference]).is_some())
    }

    fn ensure_worktree(&self) -> Result<(), PortError> {
        if self.worktree.exists() {
            return self.worktree_branch().map(|_| ());
        }
        let start = self
            .default_branch()
            .ok_or_else(|| PortError(format!("{} has no default branch", self.remote)))?;
        let session: String = self
            .session8
            .chars()
            .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
            .collect();
        let base = format!("{BRANCH_PREFIX}{}-{session}", self.date);
        let mut branch = base.clone();
        let mut next = 2_u32;
        while self.branch_exists(&branch) {
            branch = format!("{base}-{next}");
            next += 1;
        }
        let path = self.worktree.to_string_lossy().into_owned();
        git(
            &self.repo,
            &[
                "worktree",
                "add",
                "--no-track",
                "-b",
                &branch,
                &path,
                &start,
            ],
            COMMIT_DEADLINE,
        )
        .map(|_| ())
    }

    fn gh(&self, args: &[&str]) -> Result<Finished, PortError> {
        let mut command = Command::new("gh");
        command.current_dir(&self.worktree).args(args);
        run(command, "gh", GH_DEADLINE)
    }

    /// The open pull request of `branch`, opened when there is none.
    fn pull_request(&self, branch: &str) -> Result<Published, PortError> {
        let unserved = |stderr: &str| {
            let lower = stderr.to_ascii_lowercase();
            ["known github host", "no git remotes found"]
                .iter()
                .any(|needle| lower.contains(needle))
        };
        let pushed_only = || Published::PushedOnly {
            branch: branch.to_string(),
        };
        let listed = self.gh(&[
            "pr", "list", "--head", branch, "--state", "open", "--json", "url",
        ])?;
        if !listed.success {
            if unserved(&listed.stderr) {
                return Ok(pushed_only());
            }
            return Err(PortError(format!(
                "gh pr list failed: {}",
                listed.stderr.trim()
            )));
        }
        let open: serde_json::Value = serde_json::from_str(listed.stdout.trim())
            .map_err(|error| PortError(format!("gh pr list printed no JSON: {error}")))?;
        if let Some(url) = open[0]["url"].as_str() {
            return Ok(Published::PullRequest(url.to_string()));
        }
        let base = self
            .default_branch()
            .and_then(|name| {
                name.strip_prefix(&format!("{}/", self.remote))
                    .map(str::to_string)
            })
            .ok_or_else(|| PortError(format!("{} has no default branch", self.remote)))?;
        let created = self.gh(&[
            "pr",
            "create",
            "--title",
            "docs(programme): file inbox lines",
            "--body",
            "Tickets filed by `relais programme file-inbox` from the repository's inbox.",
            "--base",
            &base,
            "--head",
            branch,
        ])?;
        if !created.success {
            if unserved(&created.stderr) {
                return Ok(pushed_only());
            }
            return Err(PortError(format!(
                "gh pr create failed: {}",
                created.stderr.trim()
            )));
        }
        created
            .stdout
            .lines()
            .map(str::trim)
            .rfind(|line| !line.is_empty())
            .map(|line| Published::PullRequest(line.to_string()))
            .ok_or_else(|| PortError("gh pr create printed no URL".to_string()))
    }

    fn push_and_open(&self, branch: &str) -> Result<Published, PortError> {
        let mut push = git_command(&self.worktree);
        push.args(["push", "--quiet", "--set-upstream", &self.remote, branch])
            .env("GIT_SSH_COMMAND", ssh_command());
        checked(push, "git push", PUSH_DEADLINE)?;
        self.pull_request(branch)
    }
}

impl InboxPort for GitInboxPort {
    fn refresh(&mut self, slugs: &BTreeSet<String>) -> Result<(), PortError> {
        ids::fetch_branches(&self.repo, &self.remote).map_err(PortError)?;
        for slug in slugs {
            ids::fetch_reservations(&self.repo, &self.remote, slug).map_err(PortError)?;
        }
        Ok(())
    }

    fn map_state(&self, slug: &str) -> Result<MapState, PortError> {
        let map = self.default_branch().and_then(|branch| {
            self.show(
                &format!("refs/remotes/{branch}"),
                &format!("docs/programmes/{slug}/map.md"),
            )
        });
        let Some(text) = map else {
            return Ok(MapState::Missing);
        };
        Ok(match parse_map(&text).0.status() {
            Some(MapStatus::Proposed | MapStatus::Abandoned | MapStatus::Done) => MapState::Closed,
            Some(MapStatus::Approved | MapStatus::Standing) | None => MapState::Open,
        })
    }

    fn held(&self, slug: &str, name_slug: &str) -> Result<Vec<Held>, PortError> {
        let mut held = Vec::new();
        if let Some(branch) = self.default_branch() {
            held.extend(self.tickets_at(&format!("refs/remotes/{branch}"), slug, name_slug));
        }
        if self.worktree.exists() {
            let local = format!("refs/heads/{}", self.worktree_branch()?);
            held.extend(self.tickets_at(&local, slug, name_slug));
        }
        let today = chrono::Local::now().date_naive();
        for reservation in ids::read_reservations(&self.repo, slug).map_err(PortError)? {
            let committed = held.iter().any(
                |found| matches!(found, Held::Ticket { stem, .. } if *stem == reservation.stem),
            );
            if committed || !is_stem_of(&reservation.stem, name_slug) {
                continue;
            }
            let branch = ids::branch_holding(&self.repo, &self.remote, slug, &reservation.stem);
            if let Some(branch) = branch {
                let reference = format!("refs/remotes/{}/{branch}", self.remote);
                if let Some(body) = self.show(&reference, &ticket_path(slug, &reservation.stem)) {
                    held.push(Held::Ticket {
                        stem: reservation.stem,
                        body,
                    });
                }
                continue;
            }
            let age = chrono::NaiveDate::parse_from_str(&reservation.date, "%Y-%m-%d")
                .ok()
                .map(|date| (today - date).num_days());
            if id_state(age, Landed::No, None) == IdState::Reserved {
                held.push(Held::Reservation {
                    pair: reservation.pair,
                    name: reservation.name,
                    session: reservation.session,
                });
            }
        }
        Ok(held)
    }

    fn reserve(
        &mut self,
        slug: &str,
        name_slug: &str,
        name: &str,
    ) -> Result<Reserved, ids::Failure> {
        let session = format!("{SESSION_PREFIX}{}", self.session8);
        let request = Request {
            repo: &self.repo,
            remote: &self.remote,
            slug,
            name_slug,
            name,
            session: &session,
            date: &self.date,
        };
        (self.allocate)(&request)
    }

    fn commit_ticket(&mut self, slug: &str, stem: &str, text: &str) -> Result<(), PortError> {
        self.ensure_worktree()?;
        let relative = ticket_path(slug, stem);
        let path = self.worktree.join(&relative);
        path.parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| greenlift_core::fsutil::write_atomic(&path, text))
            .map_err(|error| PortError(format!("cannot write {}: {error}", path.display())))?;
        git(&self.worktree, &["add", "--", &relative], LOCAL_DEADLINE)?;
        let id = stem.split('-').take(2).collect::<Vec<_>>().join("-");
        let subject = format!("docs(programme): file {id}");
        git(
            &self.worktree,
            &["commit", "-q", "-m", &subject, "--", &relative],
            COMMIT_DEADLINE,
        )
        .map(|_| ())
    }

    fn pending_branch(&self) -> Result<Option<String>, PortError> {
        if !self.worktree.exists() {
            return Ok(None);
        }
        let branch = self.worktree_branch()?;
        let Some(default) = self.default_branch() else {
            return Ok(Some(branch));
        };
        let range = format!("refs/remotes/{default}..HEAD");
        let ahead = git(
            &self.worktree,
            &["rev-list", "--count", &range],
            LOCAL_DEADLINE,
        )?;
        Ok((ahead.trim() != "0").then_some(branch))
    }

    fn publish(&mut self) -> Result<Published, PortError> {
        let branch = self.worktree_branch()?;
        let published = self.push_and_open(&branch).map_err(|error| {
            PortError(format!(
                "{error}\nthe commits are on branch {branch} in {}",
                self.worktree.display()
            ))
        })?;
        let path = self.worktree.to_string_lossy().into_owned();
        if let Err(error) = git(&self.repo, &["worktree", "remove", &path], LOCAL_DEADLINE) {
            eprintln!("relais: the inbox worktree stays at {path}: {error}");
        }
        Ok(published)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stem_is_an_id_then_the_name_slug() {
        assert!(is_stem_of("amber-otter-fix-it", "fix-it"));
        assert!(is_stem_of("f205-fix-it", "fix-it"));
        assert!(!is_stem_of("amber-otter-also-fix-it", "fix-it"));
        assert!(!is_stem_of("fix-it", "fix-it"));
    }
}
