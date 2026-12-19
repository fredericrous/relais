//! `relais programme holders [--json]`: a read-only view of what is held.
//! It merges the selected shared state's own list (`SharedState::holds`)
//! with this node's programme claim files. It fetches nothing, writes
//! nothing and prompts nothing.

use std::io::IsTerminal;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, SecondsFormat};
use relais::shared_state::node::{local_holds, within, Unanswered};
use relais::shared_state::{
    Hold, HoldKind, Holds, ResourceId, SharedState, SharedStateError, HOLDS_UNSUPPORTED,
};
use serde_json::{json, Value};

use super::super::decision_record::print_error_object;
use super::{print_stdout, CliError, CliOutcome, Format};

/// How long the shared state may take to list its holds.
const HOLDS_WAIT: Duration = Duration::from_secs(5);

/// Where a row of the view came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    Primary,
    ClaimFile,
}

impl Source {
    fn as_str(self) -> &'static str {
        match self {
            Source::Primary => "primary",
            Source::ClaimFile => "claim-file",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) hold: Hold,
    pub(crate) source: Source,
}

/// The merged list, and what is to be said about it on stderr.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct View {
    pub(crate) rows: Vec<Row>,
    pub(crate) complete: bool,
    /// Why the primary's list is missing or partial; `None` when it is whole.
    pub(crate) partial: Option<String>,
    pub(crate) conflicts: Vec<String>,
}

fn is_unsupported(e: &SharedStateError) -> bool {
    matches!(e, SharedStateError::Refused { reason } if reason == HOLDS_UNSUPPORTED)
}

/// The text `partial` carries for a primary that did not answer with a
/// whole list.
fn partial_of(answer: &Result<Holds, SharedStateError>) -> Option<String> {
    match answer {
        Ok(holds) if holds.complete => None,
        Ok(_) => Some("this node's view only".to_string()),
        Err(e) if is_unsupported(e) => Some("not supported".to_string()),
        Err(SharedStateError::Unreachable { .. }) => Some("unreachable".to_string()),
        Err(SharedStateError::Refused { reason }) => Some(reason.clone()),
        Err(other) => Some(other.to_string()),
    }
}

/// Merge by (kind, resource): the primary's row wins and the claim file
/// fills only its `None` fields when the holders match; a differing holder
/// keeps both rows and says so.
pub(crate) fn merge(answer: Result<Holds, SharedStateError>, claims: Vec<Hold>) -> View {
    let partial = partial_of(&answer);
    let (primary, complete) = match answer {
        Ok(holds) => (holds.holds, holds.complete),
        Err(_) => (Vec::new(), false),
    };
    let mut rows: Vec<Row> = primary
        .into_iter()
        .map(|hold| Row {
            hold,
            source: Source::Primary,
        })
        .collect();
    let mut conflicts = Vec::new();
    for claim in claims {
        let same_resource = rows.iter_mut().find(|row| {
            row.source == Source::Primary
                && row.hold.kind == claim.kind
                && row.hold.resource == claim.resource
        });
        match same_resource {
            Some(row) if row.hold.holder == claim.holder => fill(&mut row.hold, &claim),
            Some(row) => {
                conflicts.push(format!(
                    "{} is held by {} in the primary and by {} in a claim file",
                    key(&claim.resource),
                    row.hold.holder.id,
                    claim.holder.id
                ));
                rows.push(Row {
                    hold: claim,
                    source: Source::ClaimFile,
                });
            }
            None => rows.push(Row {
                hold: claim,
                source: Source::ClaimFile,
            }),
        }
    }
    rows.sort_by(|a, b| {
        (a.hold.kind, key(&a.hold.resource), a.source_rank()).cmp(&(
            b.hold.kind,
            key(&b.hold.resource),
            b.source_rank(),
        ))
    });
    View {
        rows,
        complete,
        partial,
        conflicts,
    }
}

impl Row {
    fn source_rank(&self) -> u8 {
        match self.source {
            Source::Primary => 0,
            Source::ClaimFile => 1,
        }
    }
}

fn fill(into: &mut Hold, from: &Hold) {
    if into.node.is_none() {
        into.node.clone_from(&from.node);
    }
    into.epoch = into.epoch.or(from.epoch);
    into.acquired_at = into.acquired_at.or(from.acquired_at);
    into.renewed_at = into.renewed_at.or(from.renewed_at);
    into.expires_at = into.expires_at.or(from.expires_at);
}

/// The resource without its kind, which has a column of its own.
fn key(resource: &ResourceId) -> String {
    match resource {
        ResourceId::Seat { node, dispatch } => format!("{node}/{dispatch}"),
        ResourceId::Ticket { repo_key, slug, id } => format!("{repo_key}/{slug}/{id}"),
        ResourceId::Intent(id) => id.clone(),
    }
}

fn kind_name(kind: HoldKind) -> &'static str {
    match kind {
        HoldKind::Seat => "seat",
        HoldKind::Ticket => "ticket",
        HoldKind::Intent => "intent",
    }
}

/// A field with its control characters (tab and newline included) escaped,
/// so one row stays one line.
fn escaped(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_control() {
                c.escape_default().to_string()
            } else {
                c.to_string()
            }
        })
        .collect()
}

fn rfc3339(seconds: Option<i64>) -> String {
    seconds
        .and_then(|s| DateTime::from_timestamp(s, 0))
        .map_or_else(
            || "-".to_string(),
            |t| t.to_rfc3339_opts(SecondsFormat::Secs, true),
        )
}

pub(crate) fn render_text(view: &View, header: bool) -> String {
    if view.rows.is_empty() {
        return "no holds\n".to_string();
    }
    let mut out = String::new();
    if header {
        out.push_str("kind\tkey\tholder\tnode\tepoch\tacquired\trenewed\texpires\tsource\n");
    }
    for row in &view.rows {
        let hold = &row.hold;
        let fields = [
            kind_name(hold.kind).to_string(),
            escaped(&key(&hold.resource)),
            escaped(&hold.holder.id),
            hold.node.as_deref().map_or("-".to_string(), escaped),
            hold.epoch.map_or("-".to_string(), |e| e.to_string()),
            rfc3339(hold.acquired_at),
            rfc3339(hold.renewed_at),
            rfc3339(hold.expires_at),
            row.source.as_str().to_string(),
        ];
        out.push_str(&fields.join("\t"));
        out.push('\n');
    }
    out
}

pub(crate) fn render_json(view: &View) -> Value {
    let holds: Vec<Value> = view
        .rows
        .iter()
        .map(|row| {
            let mut value = serde_json::to_value(&row.hold).unwrap_or(Value::Null);
            value["key"] = json!(key(&row.hold.resource));
            value["source"] = json!(row.source.as_str());
            value
        })
        .collect();
    json!({
        "holds": holds,
        "complete": view.complete,
        "partial": view.partial,
    })
}

/// The shared state's list, bounded; an answer that never comes is
/// `Unreachable`.
fn ask(state: &Arc<dyn SharedState>) -> Result<Holds, SharedStateError> {
    within(state, HOLDS_WAIT, |s| s.holds()).unwrap_or_else(|unanswered: Unanswered| {
        Err(SharedStateError::Unreachable {
            detail: unanswered.to_string(),
        })
    })
}

fn fail(format: Format, error: &CliError) -> CliOutcome {
    let outcome = error.outcome();
    let message = error.to_string();
    print_error_object(format, &outcome, &message);
    eprintln!("relais: {message}");
    eprintln!("next: relais programme holders --help");
    outcome
}

pub(crate) fn holders_command(format: Format) -> Result<CliOutcome, CliError> {
    Ok(match gather(format) {
        Ok(outcome) => outcome,
        Err(error) => fail(format, &error),
    })
}

fn gather(format: Format) -> Result<CliOutcome, CliError> {
    let state = super::super::ctx::shared_state()?;
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let store = greenlift_programme::programme::claim::Store::in_state_dir(&state_dir);
    let now = greenlift_programme::programme::claim::now_unix();
    let local = local_holds(&store, now).map_err(|e| CliError::Operational {
        operation: "reading the claim files",
        cause: Box::new(e),
    })?;
    for name in &local.unreadable {
        eprintln!("relais: warning: skipped the unreadable claim file {name}");
    }
    let view = merge(ask(&state), local.holds);
    for conflict in &view.conflicts {
        eprintln!("relais: warning: conflict: {conflict}");
    }
    if !view.complete {
        let why = view.partial.as_deref().unwrap_or("this node's view only");
        eprintln!("relais: warning: local only: the primary was not asked ({why})");
        eprintln!("next: run `relais programme holders` on the other nodes");
    }
    let text = match format {
        Format::Json => format!("{}\n", render_json(&view)),
        Format::Text => render_text(&view, std::io::stdout().is_terminal()),
    };
    print_stdout(&text)?;
    Ok(CliOutcome::Accepted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use relais::shared_state::Principal;

    fn ticket(id: &str, holder: &str) -> Hold {
        Hold::new(
            HoldKind::Ticket,
            ResourceId::Ticket {
                repo_key: "r".into(),
                slug: "s".into(),
                id: id.into(),
            },
            Principal::operator(holder),
        )
    }

    #[test]
    fn the_same_hold_in_both_sources_is_one_row_and_the_primary_wins() {
        let primary = ticket("t1", "a").with_epoch(7);
        let claim = ticket("t1", "a").with_node("n1").with_renewed_at(50);
        let view = merge(Ok(Holds::new(vec![primary], true)), vec![claim]);
        assert_eq!(view.rows.len(), 1);
        let row = &view.rows[0];
        assert_eq!(row.source, Source::Primary);
        assert_eq!(row.hold.epoch, Some(7));
        assert_eq!(row.hold.node.as_deref(), Some("n1"));
        assert_eq!(row.hold.renewed_at, Some(50));
        assert!(view.conflicts.is_empty() && view.complete && view.partial.is_none());
    }

    #[test]
    fn differing_holders_give_two_rows_and_a_conflict() {
        let view = merge(
            Ok(Holds::new(vec![ticket("t1", "a")], true)),
            vec![ticket("t1", "b")],
        );
        assert_eq!(view.rows.len(), 2);
        assert_eq!(view.conflicts.len(), 1);
        assert_eq!(view.rows[0].source, Source::Primary);
        assert_eq!(view.rows[1].source, Source::ClaimFile);
    }

    #[test]
    fn a_refusal_is_reported_as_its_own_reason() {
        let unsupported = merge(
            Err(SharedStateError::Refused {
                reason: HOLDS_UNSUPPORTED.into(),
            }),
            vec![ticket("t1", "a")],
        );
        assert_eq!(unsupported.partial.as_deref(), Some("not supported"));
        assert!(!unsupported.complete);
        let other = merge(
            Err(SharedStateError::Refused {
                reason: "other".into(),
            }),
            vec![],
        );
        assert_eq!(other.partial.as_deref(), Some("other"));
        let down = merge(
            Err(SharedStateError::Unreachable {
                detail: "down".into(),
            }),
            vec![],
        );
        assert_eq!(down.partial.as_deref(), Some("unreachable"));
    }

    #[test]
    fn text_has_one_escaped_line_per_row_and_dashes_for_unknowns() {
        let view = merge(Ok(Holds::new(vec![], false)), vec![ticket("t\t1", "a")]);
        let text = render_text(&view, false);
        assert_eq!(text, "ticket\tr/s/t\\t1\ta\t-\t-\t-\t-\t-\tclaim-file\n");
        assert_eq!(
            render_text(&merge(Ok(Holds::new(vec![], true)), vec![]), true),
            "no holds\n"
        );
        assert!(render_text(&view, true).starts_with("kind\tkey\t"));
    }

    #[test]
    fn times_are_rfc3339_in_text_and_seconds_in_json() {
        let view = merge(
            Ok(Holds::new(vec![], false)),
            vec![ticket("t1", "a").with_renewed_at(86_400)],
        );
        assert!(render_text(&view, false).contains("1970-01-02T00:00:00Z"));
        let json = render_json(&view);
        assert_eq!(json["holds"][0]["renewed_at"], 86_400);
        assert_eq!(json["holds"][0]["acquired_at"], Value::Null);
        assert_eq!(json["partial"], "this node's view only");
    }
}
