//! `greenlift programme claim` and taking one ticket from a map.

use crate::cli::ctx::say;
use crate::cli::outcome::{CliError, CliOutcome};
use greenlift::shared_state::tick::NodeSession;
use greenlift::shared_state::{Selection, SharedState};
use greenlift_programme::programme::frontier::format_age;
use greenlift_programme::programme::{claim, plan_holder};
use std::path::Path;
use std::sync::Arc;

use super::check::say_notes;
use super::claim_cli::{
    claim_io, claim_outcome, claim_refusal_line, claim_store, claim_target, dir_argument,
    heal_merge_driver, paused_line, refresh_session_best_effort, refuse_tick_driven, shell_quote,
    tick_driven, unmigrated_state_lines, writing_session, Loaded,
};
use super::hold::{holder_shown, node_name, take_ticket, ClaimSite};
use super::now_unix;

/// The shared state of one command, however often it is asked for.
pub(super) type States<'a> = dyn Fn() -> Result<Arc<dyn SharedState>, CliError> + 'a;

pub(crate) fn claim_command(
    slug: &str,
    id: &str,
    dir: Option<&Path>,
    session: Option<&str>,
    contest: claim::Contest,
) -> Result<CliOutcome, CliError> {
    claim_on(
        &crate::cli::ctx::shared_state,
        slug,
        id,
        dir,
        session,
        contest,
    )
}

/// [`claim_command`] for a caller that has its command's shared state.
// holds-until: 2027-03-01 — this function is split into its read and its report once the fleet-orchestrator tickets settle
pub(super) fn claim_on(
    states: &States<'_>,
    slug: &str,
    id: &str,
    dir: Option<&Path>,
    session: Option<&str>,
    contest: claim::Contest,
) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    super::drive::inherit_unread(gate);
    let session = writing_session(session)?;
    let store = claim_store()?;
    let now = now_unix();
    let Loaded {
        state,
        ticket_repos,
        dir: programme_dir,
        map,
        paused,
        source,
    } = claim_target(gate, slug, dir, &store, now)?;
    let id = match super::resolve_in_state(&state, slug, id) {
        Ok(stem) => stem,
        Err(outcome) => return Ok(outcome),
    };
    let id = id.as_str();
    heal_merge_driver(&programme_dir);
    if let Some(refusal) = map.claim_refusal() {
        say(claim_refusal_line(slug, refusal, &programme_dir, &source));
        return Ok(CliOutcome::NeedsDecision);
    }
    if let Some(held) = paused {
        // A pause stops new work. A session already on its ticket refreshes
        // its own live work claim and goes on (fleet-orchestrator t29).
        // holds-until: 2027-03-01 — this check reads the claims without the
        // lock: a claim released before `take_ticket` is created anew on this
        // paused map, and another session's steal in that window is taken back
        // only by a holder's `--steal` already in flight; a later one is refused
        // while the pause holds. Accepted as a one-command window (t29 Decision
        // log), until the check and the write share one lock.
        if !holds_live_work_claim(&store, &state, id, &session, now)? {
            say(paused_line(slug, &held));
            for line in unmigrated_state_lines().into_iter().flatten() {
                say(line);
            }
            return Ok(CliOutcome::NeedsDecision);
        }
    }
    // The tick is the one driver of its maps (f162). A ticket session that
    // refreshes its own live claim goes on.
    // holds-until: 2027-03-01 — this read of the claims shares the lock-free
    // window the pause check above accepts, until that check and the write
    // share one lock.
    if tick_driven(&map)
        && !greenlift_programme::programme::drive::permitted(slug, id)
        && !holds_live_work_claim(&store, &state, id, &session, now)?
    {
        return Ok(refuse_tick_driven(slug, &state, id, dir));
    }
    let repo = &state.repo;
    if !state.open.contains_key(id) {
        // `next` prints `<repo> <slug> drive`: an older caller that reads
        // its third field as a ticket id lands here.
        let hint = if id == "drive" {
            "\ndrive is not a ticket id: claim each id `greenlift programme next` lists after it"
        } else {
            ""
        };
        return Err(CliError::Usage {
            detail: format!(
                "{repo} {slug} {id}: no open ticket{hint}\nsee: greenlift programme show {}",
                shell_quote(&programme_dir.to_string_lossy())
            ),
        });
    }
    let steal_flag = match contest {
        claim::Contest::Refuse => "",
        claim::Contest::Steal => " --steal",
    };
    let retry = format!(
        "greenlift programme claim {slug} {id}{}{steal_flag}",
        dir_argument(dir)
    );
    if matches!(contest, claim::Contest::Refuse)
        && !state.branch_held.contains(id)
        && ticket_repos.contains_key(id)
        && !holds_own_claim(&store, &state, id, &session, now)?
    {
        let repos = ticket_repos.get(id).cloned().unwrap_or_default();
        let key = plan_holder::ticket_key(&state.repo, slug, id);
        let own_branch = format!("prog/{slug}/{id}");
        let holder = ask_plan_holders(&repos, std::slice::from_ref(&key), id)
            .and_then(|entries| first_holder(&entries, &key, &own_branch));
        if let Some(holder) = holder {
            // The board answered without the lock; whether this session has
            // taken the claim meanwhile is read under it.
            let own_now = match store.lock(&state.key, claim::LOCK_WAIT, now) {
                Ok(_lock) => holds_own_claim(&store, &state, id, &session, now)?,
                Err(error) => return claim_outcome(error, &retry),
            };
            if !own_now {
                say(format_args!(
                    "greenlift: {} {slug} {id} is held by {}",
                    state.repo,
                    holder_name(&holder)
                ));
                say(holder_details(&holder));
                say(format_args!(
                    "next: greenlift programme next --from {}:{slug}",
                    state.repo
                ));
                say("to take it over (only when the person says so):");
                say(format_args!(
                    "greenlift programme claim {slug} {id}{} --steal",
                    dir_argument(dir)
                ));
                return Ok(CliOutcome::Blocked);
            }
        }
    }
    let shared = states()?;
    let node = node_name(&*shared)?;
    let site = ClaimSite {
        shared: &shared,
        store: &store,
        state: &state,
        node: &node,
    };
    let grant = match take_ticket(&site, id, &session, contest, now)? {
        Ok(grant) => grant,
        Err(error) => return claim_outcome(error, &retry),
    };
    match grant.taken {
        claim::Taken::Claimed { how, from } => {
            say(format_args!(
                "greenlift: {}",
                claimed_line(&state, slug, id, how, from)
            ));
            refresh_session_best_effort(&shared, &store, &session, now);
            record_owner_best_effort(&state.repo, slug, id, &session);
            Ok(CliOutcome::Accepted)
        }
        claim::Taken::Refused { holder, age_secs } => {
            for line in refusal_lines(
                shared.selection(),
                &state,
                id,
                dir,
                &holder,
                age_secs,
                grant.launched_by.as_ref(),
            ) {
                say(line);
            }
            Ok(CliOutcome::Blocked)
        }
    }
}

/// The lines of a refused claim. A shared primary ignores `--steal`, so only
/// a local state offers it; a ticket another node ran is started there.
pub(super) fn refusal_lines(
    selection: Selection,
    state: &claim::ProgrammeState,
    id: &str,
    dir: Option<&Path>,
    holder: &claim::Holder,
    age_secs: u64,
    launched_by: Option<&NodeSession>,
) -> Vec<String> {
    let (repo, slug) = (&state.repo, &state.slug);
    if let Some(launch) = launched_by {
        return vec![
            format!(
                "greenlift: {repo} {slug} {id} is on {}, in session {}",
                launch.node,
                holder_shown(holder)
            ),
            format!("next: on {}, greenlift programme drive {slug}", launch.node),
        ];
    }
    let mut lines = vec![
        format!(
            "greenlift: {}",
            held_line(state, slug, id, holder, age_secs)
        ),
        format!("next: greenlift programme next --from {repo}:{slug}"),
    ];
    if selection == Selection::Local {
        lines.push("to take it over (only when the person says so):".to_string());
        lines.push(format!(
            "greenlift programme claim {slug} {id}{} --steal",
            dir_argument(dir)
        ));
    }
    lines
}

// holds-until: greenbelay has a ticket-only `owner claim` — greenbelay runs in
// the caller's directory and takes its worktree too, so a driver claiming
// from the main checkout takes that checkout (follow-ups f41 Resolution).
/// Mirrors a claim `session` now holds into greenbelay's owner store, when
/// `session` is the Claude Code session this process runs under: greenbelay
/// finds its session from the parent processes, never from an argument. The
/// programme lock is released by now. Never changes the exit status.
fn record_owner_best_effort(repo: &str, slug: &str, id: &str, session: &str) {
    use greenlift_programme::programme::owner_record;
    let host = std::env::var("CLAUDE_CODE_SESSION_ID").unwrap_or_default();
    if host.is_empty() || host != session {
        return;
    }
    let key = owner_record::ticket_key(repo, slug, id);
    let outcome = owner_record::record_ticket(&key, owner_record::OWNER_CLAIM_TIMEOUT);
    if let Some(warning) = outcome.warning(&key) {
        say(format_args!("greenlift: warning: {warning}"));
    }
}

/// The line a claim that was written prints, after `greenlift: `.
fn claimed_line(
    state: &claim::ProgrammeState,
    slug: &str,
    id: &str,
    how: claim::Acquired,
    from: Option<claim::Holder>,
) -> String {
    let repo = &state.repo;
    match (how, from) {
        (claim::Acquired::Created, _) => format!("claimed {repo} {slug} {id}"),
        (claim::Acquired::Refreshed, _) => format!("refreshed your claim on {repo} {slug} {id}"),
        (claim::Acquired::Stole, Some(from)) => {
            format!("took {repo} {slug} {id} from {} (--steal)", from.short())
        }
        (claim::Acquired::Stole, None) => format!("took {repo} {slug} {id} (--steal)"),
    }
}

/// Whether `session` holds a live claim on `id` of `state`'s programme: the
/// board is never asked then.
fn holds_own_claim(
    store: &claim::Store,
    state: &claim::ProgrammeState,
    id: &str,
    session: &str,
    now: i64,
) -> Result<bool, CliError> {
    let holds = store.holds(&state.key, now).map_err(claim_io)?;
    Ok(holds.get(id).is_some_and(|hold| {
        matches!(&hold.holder, claim::Holder::Session { id: holder, .. } if holder == session)
    }))
}

/// Whether `session` holds ticket `id` of `state`'s programme as a live `work`
/// claim. Unlike `holds_own_claim`, this excludes the
/// claims of an ended session (`claims_of` skips those), so a paused map
/// never revives one.
fn holds_live_work_claim(
    store: &claim::Store,
    state: &claim::ProgrammeState,
    id: &str,
    session: &str,
    now: i64,
) -> Result<bool, CliError> {
    let claims = store.claims_of(session, now).map_err(claim_io)?;
    Ok(claims
        .live
        .iter()
        .any(|live| live.key == state.key && live.id == id))
}

/// Asks greenbelay's board, once, who works on `keys` (see
/// [`plan_holder`]). Any reason it cannot answer is one stderr line naming
/// `label`, and `None`: the caller goes on, since every part is optional.
fn ask_plan_holders(
    repos: &[String],
    keys: &[String],
    label: &str,
) -> Option<Vec<plan_holder::Entry>> {
    let setting = std::env::var("GREENLIFT_BOARD_TIMEOUT").ok();
    let (timeout, warning) = plan_holder::board_timeout(setting.as_deref());
    if let Some(warning) = warning {
        say(format_args!("greenlift: {warning}"));
    }
    match plan_holder::ask_board(repos, keys, timeout) {
        Ok(entries) => Some(entries),
        Err(why) => {
            say(format_args!(
                "greenlift: could not ask greenbelay board who holds {label}: {why}"
            ));
            None
        }
    }
}

/// The entry of `entries` that holds `key` for a session working in the
/// current directory, with its exemption notes printed.
fn first_holder(
    entries: &[plan_holder::Entry],
    key: &str,
    own_branch: &str,
) -> Option<plan_holder::Entry> {
    let cwd = std::env::current_dir().ok()?;
    let holders = plan_holder::holders_of(entries, key, own_branch, &cwd);
    say_notes(&holders.notes);
    holders.held.first().map(|entry| (*entry).clone())
}

/// `<repo>:<branch>` of a board entry.
fn holder_name(entry: &plan_holder::Entry) -> String {
    format!(
        "{}:{}",
        entry.repo,
        entry.branch.as_deref().unwrap_or("(detached)")
    )
}

/// The indented lines under a board holder's first line.
fn holder_details(entry: &plan_holder::Entry) -> String {
    let mut lines = Vec::new();
    if let Some(plan) = entry.plans.first() {
        lines.push(format!("  plan: {plan}"));
    }
    let live = if entry.session_live {
        " (session live)"
    } else {
        ""
    };
    let age = entry.tip_age_secs.map_or_else(String::new, |secs| {
        format!(", last commit {} ago", format_age(secs))
    });
    lines.push(format!("  worktree: {}{live}{age}", entry.path.display()));
    lines.join("\n")
}

/// The line a refused claim prints first, after `greenlift: `.
pub(super) fn held_line(
    state: &claim::ProgrammeState,
    slug: &str,
    id: &str,
    holder: &claim::Holder,
    age_secs: u64,
) -> String {
    format!(
        "{} {slug} {id} is held by {} ({} old)",
        state.repo,
        holder_shown(holder),
        format_age(age_secs)
    )
}
