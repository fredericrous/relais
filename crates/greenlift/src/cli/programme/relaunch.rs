//! `greenlift programme relaunch`: the claim and the detached launch of a held
//! ticket, as one command (mechanical-verbs t10). It adds no policy: the
//! pause, tick-driven and kill-switch refusals are `claim`'s and `launch`'s
//! own, and it never steals a claim. It takes one of the host's places for
//! the session it starts ([`super::host_place`]).

use crate::cli::ctx::say;
use std::path::Path;
use std::sync::Arc;

use greenlift::shared_state::switch::Mirror;
use greenlift::shared_state::tick::RowChange;
use greenlift_programme::programme::claim;
use serde_json::json;

use super::hold::{node_name, release_claim, ClaimSite};
use super::host_place;
use super::launch::{launch_counted, launch_on};
use super::rearm;
use super::take::claim_on;
use super::{
    claim_store, claim_target, dir_argument, now_unix, print_stdout, shell_quote, tick_driven,
    writing_session, CliError, CliOutcome, Format, LaunchArgs, Loaded, Runs,
};
use crate::cli::ctx::StartSwitch;

/// What `relaunch` was asked for.
pub(crate) struct RelaunchArgs<'a> {
    pub(crate) slug: &'a str,
    pub(crate) id: &'a str,
    pub(crate) dir: Option<&'a Path>,
    pub(crate) session: Option<&'a str>,
}

/// Whether `claim` or `launch` will refuse the ticket for a reason of its
/// own: the pause, the map's status, a tick-driven map or the kill switch.
/// Such a stop keeps its own output, so no place is asked for.
fn refused_elsewhere(loaded: &Loaded, slug: &str, id: &str, switch: &StartSwitch) -> bool {
    use greenlift_programme::programme::drive;
    loaded.paused.is_some()
        || loaded.map.claim_refusal().is_some()
        || (tick_driven(&loaded.map) && !drive::permitted(slug, id))
        || switch.stopped().is_some()
}

/// The command that asks again, with the flags given.
fn retry_line(args: &RelaunchArgs<'_>, id: &str) -> String {
    let session = args.session.map_or_else(String::new, |session| {
        format!(" --session {}", shell_quote(session))
    });
    format!(
        "greenlift programme relaunch {} {id}{}{session}",
        args.slug,
        dir_argument(args.dir)
    )
}

/// Prints the facts of a ticket that stays as it is, as one JSON line.
fn stop(facts: &serde_json::Value) -> Result<CliOutcome, CliError> {
    print_stdout(&format!("{facts}\n"))?;
    Ok(CliOutcome::Blocked)
}

/// The `claimed` stop's facts when a session other than `session` holds the
/// ticket.
fn held_by_another(
    hold: Option<&claim::Hold>,
    session: &str,
    repo: &str,
    slug: &str,
    id: &str,
    now: i64,
) -> Option<serde_json::Value> {
    let hold = hold?;
    let (holder, kind) = match &hold.holder {
        claim::Holder::Session { id: holder, .. } if holder == session => return None,
        claim::Holder::Session { id, kind } => (json!(id), json!(kind.as_str())),
        claim::Holder::Unreadable => (json!(null), json!("unreadable")),
    };
    Some(json!({
        "repo": repo, "slug": slug, "ticket": id,
        "stopped": "claimed",
        "holder": holder, "kind": kind,
        "since": hold.since,
        "age_secs": now.saturating_sub(hold.since),
    }))
}

// holds-until: 2027-03-01 — `relaunch_command` is over the 100-line function limit; its reads, claim, launch and release are split before this date
pub(crate) fn relaunch_command(args: &RelaunchArgs<'_>) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let session = writing_session(args.session)?;
    let (slug, id) = (args.slug, args.id);
    let store = claim_store()?;
    let now = now_unix();
    let loaded = claim_target(gate, slug, args.dir, &store, now)?;
    let state = &loaded.state;
    let id = match super::resolve_in_state(state, slug, id) {
        Ok(stem) => stem,
        Err(outcome) => return Ok(outcome),
    };
    let id = id.as_str();
    if !state.open.contains_key(id) {
        return stop(&json!({
            "repo": state.repo, "slug": slug, "ticket": id,
            "stopped": "not_open",
            "closed": state.closed.contains(id),
        }));
    }
    let holds = store.holds(&state.key, now).map_err(super::claim_io)?;
    // Past the refusal below, a hold on the ticket is this session's own.
    let held_before = holds.contains_key(id);
    if let Some(facts) = held_by_another(holds.get(id), &session, &state.repo, slug, id, now) {
        return stop(&facts);
    }
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    if let Some(refused) = rearm::refuse_bounced(&state_dir, &state.key, &state.repo, slug, id)? {
        return Ok(refused);
    }
    // Held until the claim below is written, so the claims never pass the cap.
    let shared = crate::cli::ctx::shared_state();
    let switch = StartSwitch::new(shared.as_ref(), &state_dir, Mirror::Write);
    let place = if refused_elsewhere(&loaded, slug, id, &switch) {
        None
    } else {
        match host_place::ask(&state_dir, &store, &state.key, id)? {
            host_place::Asked::Place { lock, .. } => Some(lock),
            host_place::Asked::Interrupted(signal) => {
                return Ok(super::drive::signal_outcome(signal))
            }
            host_place::Asked::Refused(refused) => {
                say(format_args!(
                    "greenlift: {} {slug} {id}: {}",
                    state.repo,
                    refused.reason()
                ));
                say(format_args!("next: {}", retry_line(args, id)));
                return stop(&refused.facts(&state.repo, slug, id));
            }
        }
    };
    // One shared state for the claim, the launch and the release.
    let shared = crate::cli::ctx::shared_state()?;
    let states = || Ok(Arc::clone(&shared));
    let claimed = claim_on(
        &states,
        slug,
        id,
        args.dir,
        Some(&session),
        claim::Contest::Refuse,
    )?;
    // With no place taken here, a refusal that has since lifted leaves
    // `launch` to ask for one itself.
    let launch = if place.is_some() {
        launch_counted
    } else {
        launch_on
    };
    drop(place);
    if !matches!(claimed, CliOutcome::Accepted) {
        return Ok(claimed);
    }
    let launched = launch(
        &states,
        &LaunchArgs {
            slug,
            id,
            dir: args.dir,
            driver: Some(&session),
            model: None,
            budget_cap: None,
            permission_mode: "bypassPermissions",
            runs: Runs::Here,
            detach: true,
            format: Format::Text,
            // The claim taken here goes back when the launch fails, so `launch`
            // alone would be refused.
            retry: Some(&retry_line(args, id)),
        },
    );
    if !matches!(launched, Ok(CliOutcome::Accepted)) {
        // A detached launch that is not accepted started no session. The
        // claim this command took goes back, so the retry, a new session, is
        // not refused as `claimed` (f221).
        if !held_before {
            let node = node_name(&*shared)?;
            let site = ClaimSite {
                shared: &shared,
                store: &store,
                state,
                node: &node,
            };
            release_claim(&site, id, &session, RowChange::Keep, now_unix());
        }
        let facts = json!({
            "repo": state.repo, "slug": slug, "ticket": id,
            "stopped": "launch_failed",
        });
        // The launch's own outcome is the answer: a failed write of this
        // line must not replace it.
        if let Err(error) = print_stdout(&format!("{facts}\n")) {
            say(format_args!(
                "greenlift: warning: could not print the launch failure: {error}"
            ));
        }
    }
    launched
}
