//! `relais programme relaunch`: the claim and the detached launch of a held
//! ticket, as one command (mechanical-verbs t10). It adds no policy: the
//! pause, tick-driven and kill-switch refusals are `claim`'s and `launch`'s
//! own, and it never steals a claim.

use std::path::Path;

use greenlift_programme::programme::claim;
use serde_json::json;

use super::{
    claim_command, claim_store, claim_target, launch_command, now_unix, print_stdout,
    writing_session, CliError, CliOutcome, Format, LaunchArgs,
};

/// What `relaunch` was asked for.
pub(crate) struct RelaunchArgs<'a> {
    pub(crate) slug: &'a str,
    pub(crate) id: &'a str,
    pub(crate) dir: Option<&'a Path>,
    pub(crate) session: Option<&'a str>,
}

/// Prints the facts of a ticket that stays as it is, as one JSON line.
fn stop(facts: &serde_json::Value) -> Result<CliOutcome, CliError> {
    print_stdout(&format!("{facts}\n"))?;
    Ok(CliOutcome::Blocked)
}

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
    if let Some(hold) = holds.get(id) {
        let own = matches!(
            &hold.holder,
            claim::Holder::Session { id: holder, .. } if *holder == session
        );
        if !own {
            let (holder, kind) = match &hold.holder {
                claim::Holder::Session { id, kind } => (json!(id), json!(kind.as_str())),
                claim::Holder::Unreadable => (json!(null), json!("unreadable")),
            };
            return stop(&json!({
                "repo": state.repo, "slug": slug, "ticket": id,
                "stopped": "claimed",
                "holder": holder, "kind": kind,
                "since": hold.since,
                "age_secs": now.saturating_sub(hold.since),
            }));
        }
    }
    let claimed = claim_command(slug, id, args.dir, Some(&session), claim::Contest::Refuse)?;
    if !matches!(claimed, CliOutcome::Accepted) {
        return Ok(claimed);
    }
    launch_command(&LaunchArgs {
        slug,
        id,
        dir: args.dir,
        driver: Some(&session),
        model: None,
        budget_cap: None,
        permission_mode: "bypassPermissions",
        actor: false,
        detach: true,
        format: Format::Text,
    })
}
