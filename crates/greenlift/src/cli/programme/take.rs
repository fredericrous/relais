//! `greenlift programme claim` and taking one ticket from a map.

use crate::cli::outcome::{CliError, CliOutcome};
use greenlift::shared_state::node::NodeError;
use greenlift_programme::programme::frontier::format_age;
use greenlift_programme::programme::{claim, plan_holder};
use std::path::Path;

use super::claim_cli::{
    claim_io, claim_outcome, claim_refusal_line, claim_store, claim_target, dir_argument,
    heal_merge_driver, paused_line, refresh_session_best_effort, refuse_tick_driven, shell_quote,
    tick_driven, writing_session, Loaded,
};
use super::now_unix;

// holds-until: 2027-03-01 — this function is split into its read and its report once the fleet-orchestrator tickets settle
pub(crate) fn claim_command(
    slug: &str,
    id: &str,
    dir: Option<&Path>,
    session: Option<&str>,
    contest: claim::Contest,
) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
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
        eprintln!(
            "{}",
            claim_refusal_line(slug, refusal, &programme_dir, &source)
        );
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
            eprintln!("{}", paused_line(slug, &held));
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
                eprintln!(
                    "greenlift: {} {slug} {id} is held by {}",
                    state.repo,
                    holder_name(&holder)
                );
                eprintln!("{}", holder_details(&holder));
                eprintln!(
                    "next: greenlift programme next --from {}:{slug}",
                    state.repo
                );
                eprintln!("to take it over (only when the person says so):");
                eprintln!(
                    "greenlift programme claim {slug} {id}{} --steal",
                    dir_argument(dir)
                );
                return Ok(CliOutcome::Blocked);
            }
        }
    }
    let shared = crate::cli::ctx::shared_state()?;
    match take_ticket(&*shared, &store, &state, id, &session, contest, now)? {
        Err(error) => claim_outcome(error, &retry),
        Ok(claim::Taken::Claimed { how, from }) => {
            eprintln!("greenlift: {}", claimed_line(&state, slug, id, how, from));
            refresh_session_best_effort(&shared, &store, &session, now);
            record_owner_best_effort(&state.repo, slug, id, &session);
            Ok(CliOutcome::Accepted)
        }
        Ok(claim::Taken::Refused { holder, age_secs }) => {
            eprintln!(
                "greenlift: {}",
                held_line(&state, slug, id, &holder, age_secs)
            );
            eprintln!("next: greenlift programme next --from {repo}:{slug}");
            eprintln!("to take it over (only when the person says so):");
            eprintln!(
                "greenlift programme claim {slug} {id}{} --steal",
                dir_argument(dir)
            );
            Ok(CliOutcome::Blocked)
        }
    }
}

/// Claims `id` of `state` for `session` as `work`, through the shared state
/// and then the claim file: the core `claim` runs. It prints
/// nothing but the one line a shared hold that could not be given back
/// earns. The inner error is a claim-store failure (a lock that stayed
/// held, or I/O), which each caller reports its own way.
pub(super) fn take_ticket(
    shared: &dyn greenlift::shared_state::SharedState,
    store: &claim::Store,
    state: &claim::ProgrammeState,
    id: &str,
    session: &str,
    contest: claim::Contest,
    now: i64,
) -> Result<Result<claim::Taken, claim::ClaimError>, CliError> {
    store.forget_ended(session).map_err(claim_io)?;
    let holder = greenlift::shared_state::Principal::operator(session.to_string());
    let Some(node) = greenlift::shared_state::node::seat_holder(
        shared.selection(),
        greenlift_core::procs::host_name(),
    ) else {
        return Err(crate::cli::ctx::node_error(
            "claiming the ticket",
            NodeError::Shared(greenlift::shared_state::SharedStateError::Refused {
                reason: "this host has no usable name to claim under on a shared primary"
                    .to_string(),
            }),
        ));
    };
    let taken = greenlift::shared_state::node::claim_ticket(
        shared,
        store,
        &greenlift::shared_state::TicketClaim {
            key: &state.key,
            shared_key: state.shared_repo_key.as_deref(),
            node: &node.id,
            closed: &state.closed,
            id,
            holder: &holder,
            repo_display: &state.repo_path,
            contest,
            now,
        },
    )
    .map(|grant| grant.taken);
    match taken {
        Ok(taken) => Ok(Ok(taken)),
        Err(NodeError::Claim(error)) => Ok(Err(error)),
        // The claim file failed after a shared grant and the grant could
        // not be given back: the claim's own outcome still prints, with its
        // retry command, and the release failure is one more line.
        Err(NodeError::Compensation { local, release }) => match *local {
            NodeError::Claim(error) => {
                eprintln!("greenlift: the shared hold could not be given back: {release}");
                Ok(Err(error))
            }
            local => {
                let joined = NodeError::Compensation {
                    local: Box::new(local),
                    release,
                };
                Err(crate::cli::ctx::node_error("claiming the ticket", joined))
            }
        },
        Err(other) => Err(crate::cli::ctx::node_error("claiming the ticket", other)),
    }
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
        eprintln!("greenlift: warning: {warning}");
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
        eprintln!("greenlift: {warning}");
    }
    match plan_holder::ask_board(repos, keys, timeout) {
        Ok(entries) => Some(entries),
        Err(why) => {
            eprintln!("greenlift: could not ask greenbelay board who holds {label}: {why}");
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
    for note in &holders.notes {
        eprintln!("greenlift: {note}");
    }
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
        holder.short(),
        format_age(age_secs)
    )
}
