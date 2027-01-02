//! The forge of one repository's `origin`: its pull requests, the checks of
//! one and whether another is merged; it opens a pull request and reruns
//! failed checks. GitHub is asked through
//! `gh`, any other host through Forgejo's API with `curl`.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, FixedOffset, TimeDelta};
use serde::de::DeserializeOwned;
use serde::Deserialize;

pub use super::pull_request::{PrState, PullRequest};
use super::pulls_cache::{self, Dated, Kept};
use super::Checks;
use crate::programme::reap::{Out, ReadFailure, Runner, PROBE_WALL};

/// `gh pr list` stops here: a list that reaches it may be cut.
pub const GH_LIMIT: usize = 2000;
/// Forgejo's page size; a shorter page is the last.
const PAGE_SIZE: usize = 50;
/// A list still full after this many pages is cut.
const MAX_PAGES: usize = 200;

/// The fields `gh` is asked of a pull request.
const GH_PR_FIELDS: &str = "number,state,headRefName,headRefOid,isDraft,mergeable,url,body,\
                            baseRefName,isCrossRepository,headRepository,headRepositoryOwner";

const LIST_WALL: Duration = Duration::from_secs(120);
const FORGE_WALL: Duration = Duration::from_secs(60);
const CHECKS_WALL: Duration = Duration::from_secs(120);

/// How far before the kept date the recent pages are read: an update may be
/// committed after the page that should have shown it.
const RECENT_MARGIN: TimeDelta = TimeDelta::hours(1);

/// The command a [`ForgeError`] failed at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    GitConfig,
    GitRemote,
    GhPrList,
    GhPrView,
    GhPrCreate,
    GhRunList,
    GhRunRerun,
    ForgejoPullList,
    ForgejoPull,
    ForgejoPullCreate,
    CiWait,
}

impl Operation {
    fn words(self) -> &'static str {
        match self {
            Self::GitConfig => "git config",
            Self::GitRemote => "git remote get-url origin",
            Self::GhPrList => "gh pr list",
            Self::GhPrView => "gh pr view",
            Self::GhPrCreate => "gh pr create",
            Self::GhRunList => "gh run list",
            Self::GhRunRerun => "gh run rerun",
            Self::ForgejoPullList => "forgejo pull list",
            Self::ForgejoPull => "forgejo pull",
            Self::ForgejoPullCreate => "forgejo pull create",
            Self::CiWait => "greengate ci wait",
        }
    }

    /// Whether `gh` was run.
    pub fn is_gh(self) -> bool {
        match self {
            Self::GhPrList
            | Self::GhPrView
            | Self::GhPrCreate
            | Self::GhRunList
            | Self::GhRunRerun => true,
            Self::GitConfig
            | Self::GitRemote
            | Self::ForgejoPullList
            | Self::ForgejoPull
            | Self::ForgejoPullCreate
            | Self::CiWait => false,
        }
    }
}

impl fmt::Display for Operation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.words())
    }
}

/// Why the forge could not be read.
#[derive(Debug)]
pub enum ForgeError {
    /// A deferred signal ended a read: nothing is known and nothing failed.
    Interrupted,
    /// `origin`'s URL names no host, owner and repository. The URL is kept
    /// without its user part.
    Remote { url: String },
    /// A command did not run, or exited non-zero.
    Run {
        operation: Operation,
        detail: String,
    },
    /// The answer is not the document expected.
    Response {
        operation: Operation,
        cause: serde_json::Error,
    },
    /// The list reached its limit, so pull requests may be missing.
    Cut { operation: Operation, limit: usize },
    /// A `merge-after:` name that is no repository.
    Repository { name: String },
    /// Whether the pull request a `merge-after:` names is merged could not
    /// be read.
    MergeAfter {
        /// `owner/name` of the pull request looked up.
        repo: String,
        number: u64,
        /// The pull request whose body names it, when it is not the judged
        /// branch's own.
        candidate: Option<u64>,
        cause: Box<ForgeError>,
    },
}

impl ForgeError {
    /// The command that failed; `None` when none was run.
    pub fn operation(&self) -> Option<Operation> {
        match self {
            Self::Run { operation, .. }
            | Self::Response { operation, .. }
            | Self::Cut { operation, .. } => Some(*operation),
            Self::MergeAfter { cause, .. } => cause.operation(),
            Self::Interrupted | Self::Remote { .. } | Self::Repository { .. } => None,
        }
    }
}

impl fmt::Display for ForgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Interrupted => f.write_str("interrupted"),
            Self::Remote { url } => write!(f, "cannot parse git remote `{url}`"),
            Self::Run { operation, detail } => write!(f, "{operation}: {detail}"),
            Self::Response { operation, cause } => write!(f, "{operation}: {cause}"),
            Self::Cut { operation, limit } => {
                write!(f, "{operation}: list cut at {limit} pull requests")
            }
            Self::Repository { name } => write!(f, "`{name}` names no repository"),
            Self::MergeAfter {
                repo,
                number,
                candidate,
                cause,
            } => {
                write!(f, "merge-after {repo}#{number}")?;
                if let Some(candidate) = candidate {
                    write!(f, " of #{candidate}")?;
                }
                write!(f, ": {cause}")
            }
        }
    }
}

impl std::error::Error for ForgeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Response { cause, .. } => Some(cause),
            Self::MergeAfter { cause, .. } => Some(cause.as_ref()),
            Self::Interrupted
            | Self::Remote { .. }
            | Self::Run { .. }
            | Self::Cut { .. }
            | Self::Repository { .. } => None,
        }
    }
}

/// Which API a host speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForgeKind {
    Github,
    Forgejo,
}

/// The repository `origin` names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    pub kind: ForgeKind,
    pub host: String,
    pub owner: String,
    pub name: String,
}

/// An owner or repository name that cannot leave its place in a URL.
fn is_segment(part: &str) -> bool {
    !matches!(part, "" | "." | "..")
        && part
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// `url` without the user part of its authority, which may hold a token.
fn without_user(url: &str) -> String {
    let (scheme, rest) = url
        .split_once("://")
        .map_or(("", url), |(scheme, rest)| (scheme, rest));
    let end = rest.find('/').unwrap_or(rest.len());
    let rest = rest[..end].rfind('@').map_or(rest, |at| &rest[at + 1..]);
    if scheme.is_empty() {
        rest.to_string()
    } else {
        format!("{scheme}://{rest}")
    }
}

/// Parses `https://host/o/r(.git)`, `ssh://[user@]host[:port]/o/r` and
/// scp-like `[user@]host:o/r(.git)`, as greengate does: `github.com` is
/// GitHub and any other host is Forgejo.
pub fn parse_remote(url: &str) -> Result<Remote, ForgeError> {
    let trimmed = url.trim();
    let bad = || ForgeError::Remote {
        url: without_user(trimmed),
    };
    let (authority, path) = match trimmed.split_once("://") {
        Some((_, rest)) => rest.split_once('/').ok_or_else(bad)?,
        None => trimmed
            .split_once(':')
            .filter(|(authority, _)| !authority.contains('/'))
            .ok_or_else(bad)?,
    };
    let host = authority.rsplit('@').next().unwrap_or(authority);
    let host = host.split(':').next().unwrap_or(host).to_ascii_lowercase();
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, name) = path.split_once('/').ok_or_else(bad)?;
    if !is_segment(&host) || !is_segment(owner) || !is_segment(name) {
        return Err(bad());
    }
    let kind = if host == "github.com" {
        ForgeKind::Github
    } else {
        ForgeKind::Forgejo
    };
    Ok(Remote {
        kind,
        host,
        owner: owner.to_string(),
        name: name.to_string(),
    })
}

#[derive(Deserialize)]
enum GhState {
    #[serde(rename = "OPEN")]
    Open,
    #[serde(rename = "MERGED")]
    Merged,
    #[serde(rename = "CLOSED")]
    Closed,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GhPr {
    number: u64,
    state: GhState,
    head_ref_name: String,
    head_ref_oid: String,
    #[serde(default)]
    base_ref_name: Option<String>,
    is_draft: bool,
    mergeable: String,
    url: String,
    body: String,
    is_cross_repository: bool,
    #[serde(default)]
    head_repository: Option<GhRepository>,
    #[serde(default)]
    head_repository_owner: Option<GhOwner>,
}

#[derive(Deserialize)]
struct GhRepository {
    name: String,
}

#[derive(Deserialize)]
struct GhOwner {
    login: String,
}

impl From<GhPr> for PullRequest {
    fn from(pr: GhPr) -> Self {
        Self {
            number: pr.number,
            state: match pr.state {
                GhState::Open => PrState::Open,
                GhState::Merged => PrState::Merged,
                GhState::Closed => PrState::Closed,
            },
            head_branch: pr.head_ref_name,
            head_sha: pr.head_ref_oid,
            base_branch: pr.base_ref_name,
            draft: pr.is_draft,
            conflicting: match pr.mergeable.as_str() {
                "MERGEABLE" => Some(false),
                "CONFLICTING" => Some(true),
                _ => None,
            },
            url: pr.url,
            body: pr.body,
            cross_repository: pr.is_cross_repository,
            head_repo: pr
                .head_repository_owner
                .zip(pr.head_repository)
                .filter(|(owner, repo)| !owner.login.is_empty() && !repo.name.is_empty())
                .map(|(owner, repo)| format!("{}/{}", owner.login, repo.name)),
        }
    }
}

#[derive(Deserialize)]
struct FjHead {
    #[serde(rename = "ref")]
    name: String,
    label: String,
    sha: String,
    repo_id: i64,
    #[serde(default)]
    repo: Option<FjRepo>,
}

#[derive(Deserialize)]
struct FjRepo {
    full_name: String,
}

#[derive(Deserialize)]
struct FjBase {
    repo_id: i64,
    #[serde(default, rename = "ref")]
    name: Option<String>,
}

#[derive(Deserialize)]
struct FjPr {
    number: u64,
    state: String,
    merged: bool,
    draft: Option<bool>,
    title: String,
    mergeable: bool,
    html_url: String,
    body: Option<String>,
    head: FjHead,
    base: FjBase,
    #[serde(default)]
    updated_at: Option<String>,
}

impl From<FjPr> for Dated {
    fn from(pr: FjPr) -> Self {
        let updated = pr
            .updated_at
            .as_deref()
            .and_then(|at| DateTime::parse_from_rfc3339(at).ok());
        Self {
            updated,
            pr: PullRequest::from(pr),
        }
    }
}

impl From<FjPr> for PullRequest {
    fn from(pr: FjPr) -> Self {
        let state = match (pr.merged, pr.state.as_str()) {
            (true, _) => PrState::Merged,
            (false, "open") => PrState::Open,
            (false, _) => PrState::Closed,
        };
        // A Forgejo without the key marks a draft by its title.
        let draft = pr.draft.unwrap_or_else(|| {
            let title = pr.title.to_ascii_uppercase();
            title.starts_with("WIP:") || title.starts_with("[WIP]")
        });
        // A deleted branch is listed by its pull ref; the label keeps its name.
        let head_branch = if pr.head.name.starts_with("refs/pull/") {
            pr.head.label
        } else {
            pr.head.name
        };
        Self {
            number: pr.number,
            state,
            head_branch,
            head_sha: pr.head.sha,
            base_branch: pr.base.name,
            draft,
            // `false` also covers a check still running: not a conflict yet.
            conflicting: pr.mergeable.then_some(false),
            url: pr.html_url,
            body: pr.body.unwrap_or_default(),
            cross_repository: pr.head.repo_id != pr.base.repo_id,
            head_repo: pr.head.repo.map(|repo| repo.full_name),
        }
    }
}

#[derive(Deserialize)]
struct Rollup {
    #[serde(rename = "statusCheckRollup")]
    checks: Vec<RollupCheck>,
}

/// A check run (`status`, `conclusion`) or a commit status (`state`).
#[derive(Deserialize)]
struct RollupCheck {
    status: Option<String>,
    conclusion: Option<String>,
    state: Option<String>,
}

impl RollupCheck {
    fn passes(&self) -> bool {
        match &self.state {
            Some(state) => state == "SUCCESS",
            None => {
                self.status.as_deref() == Some("COMPLETED")
                    && matches!(
                        self.conclusion.as_deref(),
                        Some("SUCCESS" | "NEUTRAL" | "SKIPPED")
                    )
            }
        }
    }

    fn cancelled(&self) -> bool {
        self.conclusion.as_deref() == Some("CANCELLED")
    }
}

/// What [`Forge::checks`] read.
#[derive(Debug)]
pub struct CheckRead {
    pub checks: Checks,
    /// What `greengate` said when it could not judge them yet.
    pub diagnostic: Option<ForgeError>,
}

/// What `curl` authenticates with.
struct CurlAuth {
    netrc: PathBuf,
    cert: Option<String>,
    key: Option<String>,
}

/// The forge of one checkout.
pub struct Forge<'a> {
    runner: &'a dyn Runner,
    dir: &'a Path,
    remote: Remote,
    auth: CurlAuth,
}

fn run(
    runner: &dyn Runner,
    operation: Operation,
    (program, args): (&str, &[&str]),
    dir: &Path,
    wall: Duration,
) -> Result<Out, ForgeError> {
    runner
        .run(program, args, dir, wall)
        .map_err(|detail| ForgeError::Run { operation, detail })
}

/// [`run`] for a command that changes nothing, which a signal may end.
fn read(
    runner: &dyn Runner,
    operation: Operation,
    (program, args): (&str, &[&str]),
    dir: &Path,
    wall: Duration,
) -> Result<Out, ForgeError> {
    runner
        .read(program, args, dir, wall)
        .map_err(|failure| match failure {
            ReadFailure::Interrupted => ForgeError::Interrupted,
            ReadFailure::Failed(detail) | ReadFailure::Unstarted(detail) => {
                ForgeError::Run { operation, detail }
            }
        })
}

/// [`run`] or [`read`]: how a `curl` is sent, by whether it changes anything.
type CurlRunner =
    fn(&dyn Runner, Operation, (&str, &[&str]), &Path, Duration) -> Result<Out, ForgeError>;

fn failed(operation: Operation, out: &Out) -> ForgeError {
    ForgeError::Run {
        operation,
        detail: format!("exit {}: {}", out.code, super::body::last_line(out)),
    }
}

/// A git config path; `None` when unset.
fn config_path(runner: &dyn Runner, dir: &Path, key: &str) -> Result<Option<String>, ForgeError> {
    let operation = Operation::GitConfig;
    let args = ["config", "--type=path", "--get", key];
    let out = read(runner, operation, ("git", &args), dir, PROBE_WALL)?;
    match out.code {
        0 => Ok(Some(out.stdout.trim().to_string()).filter(|value| !value.is_empty())),
        1 => Ok(None),
        _ => Err(failed(operation, &out)),
    }
}

impl<'a> Forge<'a> {
    /// The forge `origin` of the checkout at `dir` names; `netrc` holds the
    /// Forgejo token.
    pub fn open(runner: &'a dyn Runner, dir: &'a Path, netrc: &Path) -> Result<Self, ForgeError> {
        let operation = Operation::GitRemote;
        let args = ["remote", "get-url", "origin"];
        let out = read(runner, operation, ("git", &args), dir, PROBE_WALL)?;
        if out.code != 0 {
            return Err(failed(operation, &out));
        }
        let remote = parse_remote(&out.stdout)?;
        let mut auth = CurlAuth {
            netrc: netrc.to_path_buf(),
            cert: None,
            key: None,
        };
        if remote.kind == ForgeKind::Forgejo {
            auth.cert = config_path(runner, dir, "greengate.ship.client-cert")?;
            auth.key = config_path(runner, dir, "greengate.ship.client-key")?;
        }
        Ok(Self {
            runner,
            dir,
            remote,
            auth,
        })
    }

    /// Which API the repository speaks.
    pub fn kind(&self) -> ForgeKind {
        self.remote.kind
    }

    fn json<T: DeserializeOwned>(
        &self,
        operation: Operation,
        command: (&str, &[&str]),
        wall: Duration,
    ) -> Result<T, ForgeError> {
        let out = read(self.runner, operation, command, self.dir, wall)?;
        if out.code != 0 {
            return Err(failed(operation, &out));
        }
        serde_json::from_str(&out.stdout).map_err(|cause| ForgeError::Response { operation, cause })
    }

    fn curl<T: DeserializeOwned>(&self, operation: Operation, path: &str) -> Result<T, ForgeError> {
        self.curl_with(operation, path, &[], read)
    }

    /// `curl` against the API, `extra` going before the URL.
    fn curl_with<T: DeserializeOwned>(
        &self,
        operation: Operation,
        path: &str,
        extra: &[&str],
        send: CurlRunner,
    ) -> Result<T, ForgeError> {
        let out = self.curl_out(operation, path, extra, send)?;
        serde_json::from_str(&out.stdout).map_err(|cause| ForgeError::Response { operation, cause })
    }

    /// What a `curl` that exited 0 printed.
    fn curl_out(
        &self,
        operation: Operation,
        path: &str,
        extra: &[&str],
        send: CurlRunner,
    ) -> Result<Out, ForgeError> {
        let netrc = self.auth.netrc.to_string_lossy();
        let url = format!("https://{}/api/v1/repos/{path}", self.remote.host);
        let mut args = vec![
            "--fail",
            "--silent",
            "--show-error",
            "--max-time",
            "30",
            "--netrc-file",
            &netrc,
        ];
        if let Some(cert) = &self.auth.cert {
            args.extend(["--cert", cert]);
        }
        if let Some(key) = &self.auth.key {
            args.extend(["--key", key]);
        }
        args.extend_from_slice(extra);
        args.push(&url);
        let command = ("curl", &args[..]);
        let out = send(self.runner, operation, command, self.dir, FORGE_WALL)?;
        if out.code != 0 {
            return Err(failed(operation, &out));
        }
        Ok(out)
    }

    fn slug(&self) -> String {
        format!("{}/{}", self.remote.owner, self.remote.name)
    }

    /// Every pull request of the repository, in every state. A list that
    /// failed or may be cut is an error. On Forgejo the closed ones are kept
    /// under `cache`; `note` is told what that file could not do, which fails
    /// nothing.
    pub fn pull_requests(
        &self,
        cache: &Path,
        note: &dyn Fn(&str),
    ) -> Result<Vec<PullRequest>, ForgeError> {
        match self.remote.kind {
            ForgeKind::Github => self.gh_pull_requests(),
            ForgeKind::Forgejo => {
                let remote = &self.remote;
                let file = pulls_cache::file_of(cache, &remote.host, &remote.owner, &remote.name);
                self.forgejo_pull_requests(&file, note)
            }
        }
    }

    fn gh_pull_requests(&self) -> Result<Vec<PullRequest>, ForgeError> {
        let operation = Operation::GhPrList;
        let slug = self.slug();
        let limit = GH_LIMIT.to_string();
        let args = [
            "pr",
            "list",
            "--repo",
            &slug,
            "--state",
            "all",
            "--limit",
            &limit,
            "--json",
            GH_PR_FIELDS,
        ];
        let listed: Vec<GhPr> = self.json(operation, ("gh", &args), LIST_WALL)?;
        if listed.len() >= GH_LIMIT {
            return Err(ForgeError::Cut {
                operation,
                limit: GH_LIMIT,
            });
        }
        Ok(listed.into_iter().map(PullRequest::from).collect())
    }

    /// The kept closed pull requests with the open and recently updated
    /// ones over them; every page when there is nothing kept to go on.
    fn forgejo_pull_requests(
        &self,
        file: &Path,
        note: &dyn Fn(&str),
    ) -> Result<Vec<PullRequest>, ForgeError> {
        let kept = pulls_cache::load(file).unwrap_or_else(|cause| {
            note(&pulls_cache::note(
                file,
                &cause.to_string(),
                "reading every page",
            ));
            None
        });
        let Some(Kept { updated_at, pulls }) = kept else {
            return self.every_page(Some(file), note);
        };
        let (open, _) = self.pages("state=open", &|_| false)?;
        let limit = updated_at - RECENT_MARGIN;
        let enough = |page: &[Dated]| {
            page.iter()
                .any(|read| read.updated.is_none_or(|at| at < limit))
        };
        let (recent, total) = self.pages("state=all&sort=recentupdate", &enough)?;
        if recent.iter().any(|read| read.updated.is_none()) {
            return self.every_page(None, note);
        }
        let read: Vec<Dated> = open.into_iter().chain(recent).collect();
        let newest = pulls_cache::newest(&read, updated_at);
        let merged = pulls_cache::by_number(
            pulls
                .into_iter()
                .chain(read.into_iter().map(|read| read.pr)),
        );
        // A deleted pull request stays in the file, and a page shift can hide
        // an open one: the server's count shows both.
        if total != Some(merged.len()) {
            let total = total.map_or_else(|| "no count".to_string(), |total| total.to_string());
            let cause = format!("{} held, {total} on the server", merged.len());
            note(&pulls_cache::note(file, &cause, "reading every page"));
            return self.every_page(Some(file), note);
        }
        if let Some(newest) = newest {
            pulls_cache::keep(file, &merged, newest, note);
        }
        Ok(merged)
    }

    /// Every page of the whole list, one entry per number; kept in `keep`
    /// when every entry is dated.
    fn every_page(
        &self,
        keep: Option<&Path>,
        note: &dyn Fn(&str),
    ) -> Result<Vec<PullRequest>, ForgeError> {
        let (read, _) = self.pages("state=all", &|_| false)?;
        let newest = pulls_cache::newest(&read, DateTime::<FixedOffset>::default());
        let pulls = pulls_cache::by_number(read.into_iter().map(|read| read.pr));
        if let Some((file, newest)) = keep.zip(newest) {
            pulls_cache::keep(file, &pulls, newest, note);
        }
        Ok(pulls)
    }

    /// The pages of `query`, up to the last one or the first that is
    /// `enough`, and the count the server gave with the first.
    fn pages(
        &self,
        query: &str,
        enough: &dyn Fn(&[Dated]) -> bool,
    ) -> Result<(Vec<Dated>, Option<usize>), ForgeError> {
        let operation = Operation::ForgejoPullList;
        let slug = self.slug();
        let mut all = Vec::new();
        let mut total = None;
        for page in 1..=MAX_PAGES {
            let path = format!("{slug}/pulls?{query}&limit={PAGE_SIZE}&page={page}");
            let extra = ["-w", r"\n%header{x-total-count}"];
            let out = self.curl_out(operation, &path, &extra, read)?;
            let (body, count) = out.stdout.rsplit_once('\n').unwrap_or((&out.stdout, ""));
            if page == 1 {
                total = count.trim().parse().ok();
            }
            let listed: Vec<FjPr> = serde_json::from_str(body)
                .map_err(|cause| ForgeError::Response { operation, cause })?;
            let short = listed.len() < PAGE_SIZE;
            let listed: Vec<Dated> = listed.into_iter().map(Dated::from).collect();
            let done = short || enough(&listed);
            all.extend(listed);
            if done {
                return Ok((all, total));
            }
        }
        Err(ForgeError::Cut {
            operation,
            limit: MAX_PAGES * PAGE_SIZE,
        })
    }

    /// Pull request `number`; `None` when the forge has none of that
    /// number.
    pub fn pull_request(&self, number: u64) -> Result<Option<PullRequest>, ForgeError> {
        let slug = self.slug();
        let read = match self.remote.kind {
            ForgeKind::Github => {
                let number = number.to_string();
                let args = [
                    "pr",
                    "view",
                    &number,
                    "--repo",
                    &slug,
                    "--json",
                    GH_PR_FIELDS,
                ];
                self.json::<GhPr>(Operation::GhPrView, ("gh", &args), FORGE_WALL)
                    .map(PullRequest::from)
            }
            ForgeKind::Forgejo => {
                let path = format!("{slug}/pulls/{number}");
                self.curl::<FjPr>(Operation::ForgejoPull, &path)
                    .map(PullRequest::from)
            }
        };
        match read {
            Ok(pr) => Ok(Some(pr)),
            // `curl --fail` and `gh` say a missing one only in words.
            Err(ForgeError::Run { detail, .. })
                if detail.contains("returned error: 404")
                    || detail.contains("Could not resolve to a PullRequest") =>
            {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    /// Opens a pull request of `head` into `base`; its number and URL.
    pub fn create(
        &self,
        head: &str,
        base: &str,
        title: &str,
        body: &str,
    ) -> Result<(u64, String), ForgeError> {
        match self.remote.kind {
            ForgeKind::Github => self.gh_create(head, base, title, body),
            ForgeKind::Forgejo => {
                #[derive(Deserialize)]
                struct Created {
                    number: u64,
                    html_url: String,
                }
                let data = serde_json::json!({
                    "head": head, "base": base, "title": title, "body": body,
                })
                .to_string();
                let extra = [
                    "--request",
                    "POST",
                    "--header",
                    "Content-Type: application/json",
                    "--data-raw",
                    &data,
                ];
                let path = format!("{}/pulls", self.slug());
                let created: Created =
                    self.curl_with(Operation::ForgejoPullCreate, &path, &extra, run)?;
                Ok((created.number, created.html_url))
            }
        }
    }

    fn gh_create(
        &self,
        head: &str,
        base: &str,
        title: &str,
        body: &str,
    ) -> Result<(u64, String), ForgeError> {
        let operation = Operation::GhPrCreate;
        let slug = self.slug();
        let args = [
            "pr", "create", "--repo", &slug, "--head", head, "--base", base, "--title", title,
            "--body", body,
        ];
        let out = run(self.runner, operation, ("gh", &args), self.dir, FORGE_WALL)?;
        if out.code != 0 {
            return Err(failed(operation, &out));
        }
        // `gh` prints the new pull request's URL last.
        let url = out.stdout.split_whitespace().last().unwrap_or_default();
        let number = url.rsplit('/').next().and_then(|last| last.parse().ok());
        match number {
            Some(number) => Ok((number, url.to_string())),
            None => Err(ForgeError::Run {
                operation,
                detail: "printed no pull request URL".into(),
            }),
        }
    }

    /// Reruns the failed jobs of every GitHub run of `head` that concluded
    /// cancelled or failure.
    pub fn rerun_failed(&self, head: &str) -> Result<(), ForgeError> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Run {
            database_id: u64,
            conclusion: Option<String>,
        }
        let slug = self.slug();
        let args = [
            "run",
            "list",
            "--commit",
            head,
            "--json",
            "databaseId,conclusion",
            "--repo",
            &slug,
        ];
        let runs: Vec<Run> = self.json(Operation::GhRunList, ("gh", &args), FORGE_WALL)?;
        let ids: Vec<String> = runs
            .iter()
            .filter(|run| matches!(run.conclusion.as_deref(), Some("cancelled" | "failure")))
            .map(|run| run.database_id.to_string())
            .collect();
        let operation = Operation::GhRunRerun;
        if ids.is_empty() {
            return Err(ForgeError::Run {
                operation,
                detail: "no cancelled or failed run of this head".into(),
            });
        }
        for id in ids {
            let args = ["run", "rerun", &id, "--failed", "--repo", &slug];
            let out = run(self.runner, operation, ("gh", &args), self.dir, FORGE_WALL)?;
            if out.code != 0 {
                return Err(failed(operation, &out));
            }
        }
        Ok(())
    }

    /// The checks of the open pull request `number`, as `greengate ci wait`
    /// judges them.
    pub fn checks(&self, number: u64) -> Result<CheckRead, ForgeError> {
        let operation = Operation::CiWait;
        let number = number.to_string();
        let args = ["ci", "wait", "--pr", &number, "--wait", "0"];
        let command = ("greengate", &args[..]);
        let out = run(self.runner, operation, command, self.dir, CHECKS_WALL)?;
        let read = |checks| CheckRead {
            checks,
            diagnostic: None,
        };
        match out.code {
            0 => Ok(read(Checks::Green)),
            10 => match self.remote.kind {
                ForgeKind::Github => self.gh_red(&number).map(read),
                ForgeKind::Forgejo => Ok(read(Checks::Red)),
            },
            11 => Ok(CheckRead {
                checks: Checks::Pending,
                diagnostic: Some(failed(operation, &out)),
            }),
            75 => Ok(read(Checks::Pending)),
            _ => Err(failed(operation, &out)),
        }
    }

    /// Red, or cancelled when nothing else failed.
    fn gh_red(&self, number: &str) -> Result<Checks, ForgeError> {
        let slug = self.slug();
        let args = [
            "pr",
            "view",
            number,
            "--repo",
            &slug,
            "--json",
            "statusCheckRollup",
        ];
        let rollup: Rollup = self.json(Operation::GhPrView, ("gh", &args), FORGE_WALL)?;
        let mut failing = rollup.checks.iter().filter(|c| !c.passes()).peekable();
        let cancelled = failing.peek().is_some() && failing.all(RollupCheck::cancelled);
        Ok(if cancelled {
            Checks::Cancelled
        } else {
            Checks::Red
        })
    }

    /// The `owner` and `name` a `merge-after:` names: `None` for this
    /// repository, a bare name for one of the same owner, else
    /// `<owner>/<repo>`.
    fn named<'b>(&'b self, repo: Option<&'b str>) -> (&'b str, &'b str) {
        match repo {
            None => (self.remote.owner.as_str(), self.remote.name.as_str()),
            Some(repo) => repo
                .split_once('/')
                .unwrap_or((self.remote.owner.as_str(), repo)),
        }
    }

    /// `owner/name` of the repository `repo` names, as [`Self::merged`] asks.
    pub(super) fn repository_of(&self, repo: Option<&str>) -> String {
        let (owner, name) = self.named(repo);
        format!("{owner}/{name}")
    }

    /// Whether pull request `number` of `repo` (see [`Self::repository_of`])
    /// is merged.
    pub fn merged(&self, repo: Option<&str>, number: u64) -> Result<bool, ForgeError> {
        let (owner, name) = self.named(repo);
        if !is_segment(owner) || !is_segment(name) {
            return Err(ForgeError::Repository {
                name: format!("{owner}/{name}"),
            });
        }
        match self.remote.kind {
            ForgeKind::Github => {
                #[derive(Deserialize)]
                struct View {
                    state: GhState,
                }
                let (slug, number) = (format!("{owner}/{name}"), number.to_string());
                let args = ["pr", "view", &number, "--repo", &slug, "--json", "state"];
                let view: View = self.json(Operation::GhPrView, ("gh", &args), FORGE_WALL)?;
                Ok(matches!(view.state, GhState::Merged))
            }
            ForgeKind::Forgejo => {
                #[derive(Deserialize)]
                struct View {
                    merged: bool,
                }
                let path = format!("{owner}/{name}/pulls/{number}");
                let view: View = self.curl(Operation::ForgejoPull, &path)?;
                Ok(view.merged)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_three_remote_forms_parse_and_the_host_picks_the_kind() {
        for url in [
            "https://github.com/acme/widget\n",
            "git@github.com:acme/widget.git",
            "ssh://git@github.com:22/acme/widget.git",
        ] {
            let remote = parse_remote(url).expect(url);
            assert_eq!(
                (remote.kind, remote.owner.as_str(), remote.name.as_str()),
                (ForgeKind::Github, "acme", "widget"),
                "{url}"
            );
        }
        let other = parse_remote("git@git.example.org:a/b.git").expect("forgejo");
        assert_eq!(
            (other.kind, other.host.as_str()),
            (ForgeKind::Forgejo, "git.example.org")
        );
        for url in ["/tmp/origin.git", "https://host/only", "host:a/../b"] {
            assert!(parse_remote(url).is_err(), "{url}");
        }
    }

    #[test]
    fn a_remote_error_never_repeats_the_user_part() {
        let error = parse_remote("https://me:s3cret@host/only").expect_err("one segment");
        assert_eq!(
            error.to_string(),
            "cannot parse git remote `https://host/only`"
        );
    }
}
