//! One repository's part of the pass: fetch, board, probe, the steps, the
//! ledger and the events.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use greenlift_programme::programme::claim::{ClaimKey, Store};
use greenlift_programme::programme::disk_floor;
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::load::ticket_closed;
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
    let claim = |branch: &str| live_claim(&store_of_claims, selected, branch);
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
