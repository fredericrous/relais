//! One repository's part of the pass: fetch, board, probe, the steps, the
//! ledger and the events.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use greenlift::shared_state::node::within;
use greenlift::shared_state::tick::{self, TicketRef as SharedTicket};
use greenlift::shared_state::{Selection, Shared, SharedState};

use greenlift_programme::programme::claim::{ClaimKey, Store};
use greenlift_programme::programme::disk_floor;
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::load::{shared_repo_key_at, ticket_closed};
use greenlift_programme::programme::model::TicketRef;
use greenlift_programme::programme::orchestrator;
use greenlift_programme::programme::reap::{Real, RealProbes, Runner};
use greenlift_programme::programme::stranded::act::Actor;
use greenlift_programme::programme::stranded::board::{parse_board, BoardBranch};
use greenlift_programme::programme::stranded::ledger::{Ledger, LedgerError, Repository};
use greenlift_programme::programme::stranded::pass::{self, Hooks, Line, Options, Outcome};
use greenlift_programme::programme::stranded::probe::{self, Branch, Probed};
use greenlift_programme::programme::stranded::{turn, Class, Event, HoldReason};
use greenlift_programme::programme::watch::roots::shell_quote;
use greenlift_programme::programme::Effects;
use serde_json::json;

use super::super::now_unix;
use super::listing::Row;
use super::{say_failure, Context, Selected};

const FETCH_WALL: Duration = Duration::from_secs(2 * 60);
/// The board took over five minutes for every repository of a host.
const BOARD_WALL: Duration = Duration::from_secs(10 * 60);

/// What one repository's pass came to.
#[derive(Default)]
pub(super) struct Done {
    pub(super) rows: Vec<Row>,
    pub(super) failed: bool,
    /// The repository could not be read.
    pub(super) unread: bool,
    /// The ledger could not be stored: no further step starts.
    pub(super) ledger_lost: bool,
}

/// Runs a command that has to exit 0; its stdout.
fn output(
    selected: &Selected,
    (program, args): (&str, &[&str]),
    wall: Duration,
) -> Result<String, String> {
    let out = RealProbes
        .run(program, args, &selected.dir, wall)
        .map_err(|cause| format!("{program}: {cause}"))?;
    if out.code != 0 {
        let said = out.stderr.lines().chain(out.stdout.lines());
        let last = said.map(str::trim).rfind(|line| !line.is_empty());
        return Err(format!(
            "{program} {} exit {}: {}",
            args.first().unwrap_or(&""),
            out.code,
            last.unwrap_or_default()
        ));
    }
    Ok(out.stdout)
}

fn board(context: &Context, selected: &Selected) -> Result<Vec<BoardBranch>, String> {
    let name = &selected.name;
    context.say(&format!("{name}: fetching origin"));
    // A dry run changes no ref but what a fetch adds: it prunes none, whatever
    // `fetch.prune` says.
    let fetch: &[&str] = match context.effects {
        Effects::Write => &["fetch", "origin", "--prune"],
        Effects::DryRun => &["fetch", "origin", "--no-prune"],
    };
    output(selected, ("git", fetch), FETCH_WALL)?;
    context.say(&format!("{name}: reading the board"));
    let args = ["board", "--repo", name, "--since", "14d", "--json"];
    let printed = output(selected, ("greenbelay", &args), BOARD_WALL)?;
    parse_board(&printed, &selected.dir).map_err(|error| error.to_string())
}

/// Whether a branch's ticket has a live claim; `None` when that cannot be
/// read.
fn live_claim(store: &Store, selected: &Selected, branch: &str) -> Option<bool> {
    let Some((slug, id)) = probe::ticket_of(branch) else {
        return Some(false);
    };
    if selected.unread.contains(slug) {
        return None;
    }
    if !selected.slugs.contains(slug) {
        return Some(false);
    }
    let key = ClaimKey {
        repo_key: selected.repo_key.clone(),
        slug: slug.to_string(),
    };
    store
        .held_ids(&key, now_unix())
        .ok()
        .map(|held| held.contains(id))
}

/// How long one row read on the shared primary may take.
const ROW_DEADLINE: Duration = Duration::from_secs(5);

/// The shared primary, for rule 5 of the takeover (ADR-0122): `None` under a
/// local state.
struct Primary {
    state: Arc<dyn SharedState>,
    node: String,
    /// The repository's key there; `None` when it could not be read.
    repo_key: Option<String>,
}

/// Whether a `prog/` branch is another holder's (ADR-0122, rule 5): its
/// launch session was fenced on this node, or the row on a shared primary
/// names another node's session. The stranded pass then treats it as claimed
/// and pushes nothing; it is asked after the drive released the claim.
struct FleetHold {
    /// `Err` when the shared state could not be opened: every `prog/` branch
    /// is unknown.
    primary: Result<Option<Primary>, String>,
    state_dir: PathBuf,
    repo_key: String,
    seen: RefCell<BTreeMap<String, Option<bool>>>,
}

impl FleetHold {
    fn open(context: &Context, selected: &Selected) -> Self {
        let primary = crate::cli::ctx::shared_state()
            .and_then(|state| {
                if state.selection() == Selection::Local {
                    return Ok(None);
                }
                let node = super::super::hold::node_name(&*state)?;
                let repo_key = shared_repo_key_at(&Gate::new(1), &selected.dir)
                    .ok()
                    .flatten();
                Ok(Some(Primary {
                    state,
                    node,
                    repo_key,
                }))
            })
            .map_err(|error| error.to_string());
        if let Err(why) = &primary {
            context.say(&format!(
                "{}: shared state unread ({why}): its prog/ branches wait for a later pass",
                selected.name
            ));
        }
        Self {
            primary,
            state_dir: context.state_dir.clone(),
            repo_key: selected.repo_key.clone(),
            seen: RefCell::new(BTreeMap::new()),
        }
    }

    /// Whether the machine may share its rows with a peer: then no `prog/`
    /// branch is rebased.
    fn shared_primary(&self) -> bool {
        !matches!(self.primary, Ok(None))
    }

    /// `Some(true)` when the branch is another holder's, `None` when that
    /// cannot be read.
    fn holds(&self, branch: &str) -> Option<bool> {
        let Some((slug, id)) = probe::ticket_of(branch) else {
            return Some(false);
        };
        if let Some(seen) = self.seen.borrow().get(branch) {
            return *seen;
        }
        let held = match fenced_here(&self.state_dir, &self.repo_key, slug, id) {
            Some(false) => match &self.primary {
                Ok(None) => Some(false),
                Err(_) => None,
                Ok(Some(primary)) => taken_elsewhere(primary, slug, id),
            },
            fenced => fenced,
        };
        self.seen.borrow_mut().insert(branch.to_string(), held);
        held
    }
}

/// Whether the latest launch of ticket `id` on this node is a session its
/// drive fenced (its `fenced-<session>` marker): a later launch here works
/// the branch again. `None` when that cannot be read.
fn fenced_here(state_dir: &Path, repo_key: &str, slug: &str, id: &str) -> Option<bool> {
    use greenlift_programme::programme::launch::record;
    let launches = record::read_programme(&record::launches_dir(state_dir), repo_key, slug).ok()?;
    let Some(latest) = launches
        .records
        .iter()
        .rev()
        .find(|launch| launch.ticket == id)
    else {
        // An unreadable record may be this ticket's latest launch.
        return launches.skipped.is_empty().then_some(false);
    };
    let marker = greenlift_programme::programme::drive::programme_dir(state_dir, repo_key, slug)
        .join(format!("fenced-{}", latest.session));
    match std::fs::symlink_metadata(&marker) {
        Ok(_) => Some(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(false),
        Err(_) => None,
    }
}

/// Whether the ticket's row names another node's session; `None` when the
/// row cannot be read.
fn taken_elsewhere(primary: &Primary, slug: &str, id: &str) -> Option<bool> {
    let ticket = SharedTicket {
        repo_key: primary.repo_key.clone()?,
        slug: slug.to_string(),
        id: id.to_string(),
    };
    let node = primary.node.clone();
    let read = within(&primary.state, ROW_DEADLINE, move |state| {
        tick::read_row(state, &ticket)
    });
    match read {
        Ok(Ok(Shared::Shared(row))) => {
            Some(row.is_some_and(|row| tick::launched_elsewhere(&row, &node).is_some()))
        }
        Ok(Ok(Shared::NodeDecides)) => Some(false),
        Ok(Err(_)) | Err(_) => None,
    }
}

/// Appends one event; what the log refused.
fn append(context: &Context, event: &serde_json::Value) -> Result<(), String> {
    orchestrator::append_json(&context.state_dir, event).map_err(|cause| {
        format!(
            "could not append to {}: {cause}",
            orchestrator::events_path(&context.state_dir).display()
        )
    })
}

fn rfc3339(at: i64) -> String {
    chrono::DateTime::from_timestamp(at, 0)
        .unwrap_or_default()
        .to_rfc3339()
}

/// The event line, with what the hold page pastes: the worktree of
/// uncommitted files, else the pull request.
fn event_of(line: &Line, branch: Option<&Branch>) -> serde_json::Value {
    let mut event = json!(line);
    event["at"] = rfc3339(line.at).into();
    if let Some(branch) = branch.filter(|_| line.kind == Event::Held) {
        if branch.class == Class::Held(HoldReason::Uncommitted) {
            if let Some(path) = &branch.worktree {
                event["path"] = path.display().to_string().into();
            }
        } else if let Some((_, url)) = &branch.pr {
            event["url"] = url.clone().into();
        }
    }
    event
}

/// Stores the document with this repository's part replaced.
fn store(
    context: &Context,
    ledger: &Ledger,
    name: &str,
    repository: &Repository,
) -> Result<(), LedgerError> {
    let mut document = ledger.clone();
    document.repos.insert(name.to_string(), repository.clone());
    document.store(&context.ledger_path())
}

/// What to run to see the read that failed: the tool itself when the reason
/// names one, rather than this pass again.
fn read_again(context: &Context, selected: &Selected, reason: &str) -> String {
    let dir = shell_quote(&selected.dir.display().to_string());
    if reason.starts_with("git fetch") {
        format!("git -C {dir} fetch origin")
    } else if reason.starts_with("gh ") || reason.starts_with("gh:") {
        format!("(cd {dir} && gh pr list --state all --limit 5)")
    } else if reason.starts_with("greenbelay") || reason.starts_with("board json") {
        format!(
            "greenbelay board --repo {} --since 14d --json",
            shell_quote(&selected.name)
        )
    } else {
        context.dry_run_again(&selected.name)
    }
}

/// Counts a repository the pass could not read; the third in a row is an
/// event.
fn unread(
    context: &Context,
    selected: &Selected,
    reason: &str,
    ledger: &Ledger,
    repository: &mut Repository,
) -> Done {
    let name = selected.name.as_str();
    let next = read_again(context, selected, reason);
    say_failure(name, None, reason, &next);
    let mut done = Done {
        failed: true,
        unread: true,
        ..Done::default()
    };
    if context.effects == Effects::DryRun {
        return done;
    }
    if repository.pass_failed() {
        let event = json!({"at": rfc3339(now_unix()), "kind": "stranded_unread",
            "repo": name, "reason": reason});
        if let Err(why) = append(context, &event) {
            say_failure(name, None, &why, &next);
            repository.page_lost();
        }
    }
    if let Err(error) = store(context, ledger, name, repository) {
        say_failure(name, None, &error.to_string(), &next);
        done.ledger_lost = true;
    }
    done
}

fn row_of(repo: &str, branch: &Branch, class: Class, outcome: Outcome) -> Row {
    Row {
        repo: repo.to_string(),
        branch: branch.name.clone(),
        pr: branch.pr.as_ref().map(|(number, _)| *number),
        url: branch.pr.as_ref().map(|(_, url)| url.clone()),
        head: branch.head.clone(),
        owner: branch.owner_id.clone(),
        class,
        outcome,
    }
}

/// The command that shows a failed branch.
fn look_at(selected: &Selected, branch: &Branch) -> String {
    match (&branch.pr, &branch.worktree) {
        (Some((_, url)), _) if url.starts_with("https://github.com/") => {
            format!("gh pr view {}", shell_quote(url))
        }
        (Some((_, url)), _) => url.clone(),
        (None, worktree) => {
            let dir = worktree.as_ref().unwrap_or(&selected.dir);
            format!(
                "git -C {} log --oneline -5 {}",
                shell_quote(&dir.display().to_string()),
                shell_quote(&branch.name)
            )
        }
    }
}

pub(super) fn pass(context: &Context, selected: &Selected, ledger: &mut Ledger) -> Done {
    let name = selected.name.as_str();
    let mut repository = ledger.repos.get(name).cloned().unwrap_or_default();
    let done = run(context, selected, ledger, &mut repository);
    if context.effects == Effects::Write {
        ledger.repos.insert(name.to_string(), repository);
    }
    done
}

fn run(
    context: &Context,
    selected: &Selected,
    ledger: &Ledger,
    repository: &mut Repository,
) -> Done {
    let name = selected.name.as_str();
    let store_of_claims = Store::in_state_dir(&context.state_dir);
    let fleet = FleetHold::open(context, selected);
    // A branch another holder has counts as claimed.
    let claim = |branch: &str| match fleet.holds(branch) {
        Some(false) => live_claim(&store_of_claims, selected, branch),
        held => held,
    };
    let netrc = context.home.join(".netrc");
    let probed: Result<Probed, String> = board(context, selected).and_then(|board| {
        let review_dir = context
            .home
            .join(".claude/greenbelay/implementation-review/by-tree");
        let record = |session: &str| {
            probe::session_record(&context.state_dir, session, greenlift_core::procs::alive)
        };
        let gate = Gate::for_open_files();
        let root = selected.dir.parent().unwrap_or(&selected.dir);
        let cause_closed = |cause: &TicketRef| ticket_closed(&gate, root, cause).ok();
        let inputs = probe::Inputs {
            repo_dir: &selected.dir,
            board: &board,
            live_claim: &claim,
            cause_closed: &cause_closed,
            record: &record,
            ledger: repository,
            review_dir: &review_dir,
            netrc: &netrc,
            now: now_unix(),
        };
        probe::probe(&RealProbes, &inputs).map_err(|error| error.to_string())
    });
    // A read a signal or the stop file cut short is no failure of the
    // repository.
    if context.should_stop() {
        return Done::default();
    }
    let probed = match probed {
        Ok(probed) => probed,
        Err(reason) => return unread(context, selected, &reason, ledger, repository),
    };
    if let Some(error) = &probed.forge_error {
        let mut done = unread(context, selected, &error.to_string(), ledger, repository);
        done.rows = probed
            .branches
            .iter()
            .map(|branch| row_of(name, branch, branch.class.clone(), Outcome::Nothing))
            .collect();
        return done;
    }
    if context.effects == Effects::Write {
        repository.pass_succeeded(now_unix());
    }
    steps(
        context,
        selected,
        ledger,
        repository,
        probed.branches,
        &claim,
        fleet.shared_primary(),
    )
}

/// A step that failed, else a fact no probe could read.
fn failure_of(row: &pass::Row, branch: &Branch) -> Option<String> {
    match (&row.outcome, &row.class) {
        (Outcome::Failed(why) | Outcome::Unsafe(why), _) => Some(why.clone()),
        // A rebase conflict or a refused merge, not a class that asks.
        (Outcome::NeedsSession(why), _) if branch.class.step().acts() => Some(why.clone()),
        (
            Outcome::Nothing
            | Outcome::Done
            | Outcome::WouldDo
            | Outcome::Deferred
            | Outcome::Finishing(_)
            | Outcome::Queued(_)
            | Outcome::Refused(_)
            | Outcome::NeedsSession(_),
            class,
        ) => matches!(class, Class::Unknown(_)).then(|| row.class.reason()),
    }
}

/// Runs the library's pass over the probed branches.
fn steps(
    context: &Context,
    selected: &Selected,
    ledger: &Ledger,
    repository: &mut Repository,
    branches: Vec<Branch>,
    claim: &dyn Fn(&str) -> Option<bool>,
    shared_primary: bool,
) -> Done {
    let name = selected.name.as_str();
    let dir = orchestrator::dir(&context.state_dir);
    let scratch = dir.join("stranded-scratch");
    // The very directory the drive gives `push_ended`.
    let markers: PathBuf = dir.join("push-failed");
    let netrc = context.home.join(".netrc");
    let turn_script = context.home.join(turn::DEFAULT_SCRIPT);
    let actor = Actor {
        runner: &Real,
        repo: name,
        repo_dir: &selected.dir,
        scratch: &scratch,
        marker_dir: &markers,
        netrc: &netrc,
        turn_script: &turn_script,
        live_claim: claim,
        now: now_unix(),
    };
    let watched = [context.state_dir.clone(), selected.dir.clone()];
    let options = Options {
        dry_run: context.effects == Effects::DryRun,
        rebase_allowed: disk_floor::check(
            &greenlift_core::disk::StatvfsProbe,
            &watched,
            context.floor,
        )
        .is_none(),
        shared_primary,
    };
    let probed: BTreeMap<String, Branch> = branches
        .iter()
        .map(|branch| (branch.name.clone(), branch.clone()))
        .collect();
    let mut lost_events = Vec::new();
    let should_stop = || context.should_stop();
    let before_step = |branch: &str, step: greenlift_programme::programme::stranded::Step| {
        context.say(&format!("{name} {branch}: {}", step.words()));
    };
    let hooks = Hooks {
        should_stop: &should_stop,
        before_step: &before_step,
        persist: &mut |repository| store(context, ledger, name, repository),
        emit: &mut |line| {
            append(context, &event_of(line, probed.get(&line.branch))).inspect_err(|why| {
                lost_events.push((line.branch.clone(), why.clone()));
            })
        },
    };
    let report = pass::run(&actor, branches, repository, options, hooks);
    let mut done = Done::default();
    for (branch, why) in lost_events {
        let next = context.dry_run_again(name);
        say_failure(name, Some(&branch), &why, &next);
        done.failed = true;
    }
    let report = match report {
        Ok(report) => report,
        Err(error) => {
            let next = context.dry_run_again(name);
            say_failure(name, None, &error.to_string(), &next);
            done.failed = true;
            done.ledger_lost = true;
            return done;
        }
    };
    if let Some(why) = &report.sweep_error {
        let next = format!(
            "git -C {} worktree list",
            shell_quote(&selected.dir.display().to_string())
        );
        say_failure(name, None, why, &next);
        done.failed = true;
    }
    for unread in &report.line_errors {
        let why = format!("the merge line cannot be read: {}", unread.why);
        say_failure(name, None, &why, &unread.next);
        done.failed = true;
    }
    for row in report.rows {
        let Some(branch) = probed.get(&row.branch) else {
            continue;
        };
        if let Some(why) = failure_of(&row, branch) {
            say_failure(name, Some(&row.branch), &why, &look_at(selected, branch));
            done.failed = true;
        }
        done.rows.push(row_of(name, branch, row.class, row.outcome));
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hold(dir: &Path, primary: Result<Option<Primary>, String>) -> FleetHold {
        FleetHold {
            primary,
            state_dir: dir.to_path_buf(),
            repo_key: "path-key".into(),
            seen: RefCell::new(BTreeMap::new()),
        }
    }

    #[test]
    fn a_branch_whose_latest_session_was_fenced_here_is_held_after_the_release() {
        use greenlift_programme::programme::launch::record;
        let dir = greenlift_core::test_support::short_temp_dir("stranded-fenced");
        let launch = |session: &str, at: i64| record::LaunchRecord {
            version: 1,
            repo: "alpha".into(),
            repo_key: "path-key".into(),
            slug: "p".into(),
            ticket: "t1".into(),
            session: session.into(),
            driver: "d".into(),
            pid: None,
            started: None,
            launcher_pid: None,
            launched_at: at,
            actor: false,
            resume: None,
            heartbeat: None,
            claimed_at: None,
            cluster: false,
            charged: Vec::new(),
            by_tick: true,
        };
        let launches = record::launches_dir(&dir);
        record::write(&launches, &launch("aa01", 100)).expect("record");
        let own = greenlift_programme::programme::drive::programme_dir(&dir, "path-key", "p");
        std::fs::create_dir_all(&own).expect("dir");
        std::fs::write(own.join("fenced-aa01"), "t1\nhomelab\n").expect("marker");
        let local = hold(&dir, Ok(None));
        assert_eq!(local.holds("prog/p/t1"), Some(true));
        assert_eq!(local.holds("prog/p/t2"), Some(false));
        assert_eq!(local.holds("feature"), Some(false));
        assert!(!local.shared_primary());

        // The ticket came back here: its new session's branch is free again.
        record::write(&launches, &launch("aa02", 200)).expect("record");
        assert_eq!(hold(&dir, Ok(None)).holds("prog/p/t1"), Some(false));
    }

    #[test]
    fn an_unopened_primary_leaves_every_prog_branch_unknown_and_unrebased() {
        let dir = greenlift_core::test_support::short_temp_dir("stranded-unread");
        let unread = hold(&dir, Err("no route".into()));
        assert_eq!(unread.holds("prog/p/t1"), None);
        assert_eq!(unread.holds("feature"), Some(false));
        assert!(unread.shared_primary());
    }

    #[test]
    fn a_row_another_node_launched_holds_the_branch() {
        use greenlift::shared_state::fake::FakeState;
        use greenlift::shared_state::{
            FleetRecord, Launched, Principal, RowState, TicketAnswer, TicketRequest,
        };
        let dir = greenlift_core::test_support::short_temp_dir("stranded-taken");
        let fake = Arc::new(FakeState::new());
        let TicketAnswer::Granted(lease) = fake
            .claim_ticket(&TicketRequest {
                repo_key: "owner:alpha".into(),
                slug: "p".into(),
                id: "t1".into(),
                holder: Principal::operator("peer"),
                contest: greenlift_programme::programme::claim::Contest::Refuse,
            })
            .expect("claim")
        else {
            panic!("granted");
        };
        let record = FleetRecord {
            node: "homelab".into(),
            session: Some("peer".into()),
            launched: Launched::Tick,
            state: RowState::Running,
            report: None,
            attempts: 0,
            cluster_failed_on: None,
        };
        fake.write_fleet_row(&lease, &record).expect("write");
        let state: Arc<dyn SharedState> = fake;
        let shared = hold(
            &dir,
            Ok(Some(Primary {
                state,
                node: "mac".into(),
                repo_key: Some("owner:alpha".into()),
            })),
        );
        assert_eq!(shared.holds("prog/p/t1"), Some(true));
        assert_eq!(shared.holds("prog/p/t2"), Some(false));
        assert!(shared.shared_primary());
    }
}
