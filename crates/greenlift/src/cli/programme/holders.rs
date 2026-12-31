//! `greenlift programme holders [--json]`: a read-only view of what is held.
//! It merges the selected shared state's own list (`SharedState::holds`)
//! with this node's programme claim files. It fetches nothing, writes
//! nothing and prompts nothing.

use std::collections::BTreeMap;
use std::io::IsTerminal;
use std::path::Path;
use std::time::Duration;

use chrono::{DateTime, SecondsFormat};
use greenlift::shared_state::node::{holds_within, local_holds};
use greenlift::shared_state::{
    Hold, HoldKind, Holds, Principal, ResourceId, Selection, SharedStateError,
};
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::load::shared_repo_key_at;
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

/// Why the view is not the whole list. `--json` carries it as
/// `{"kind", "detail"}`; stderr says it in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Partial {
    /// The shared state keeps the default: it cannot list holds.
    NotSupported,
    /// The shared state answered with this node's view only.
    LocalOnly,
    /// The primary did not answer.
    Unreachable(String),
    /// The primary refused, for this reason.
    Refused(String),
    /// The shared state failed otherwise.
    Failed(String),
}

impl Partial {
    fn kind(&self) -> &'static str {
        match self {
            Partial::NotSupported => "not_supported",
            Partial::LocalOnly => "local_only",
            Partial::Unreachable(_) => "unreachable",
            Partial::Refused(_) => "refused",
            Partial::Failed(_) => "failed",
        }
    }

    fn detail(&self) -> Option<&str> {
        match self {
            Partial::NotSupported | Partial::LocalOnly => None,
            Partial::Unreachable(d) | Partial::Refused(d) | Partial::Failed(d) => Some(d),
        }
    }

    /// The stderr warning and its `next:` line.
    fn warning(&self) -> (String, &'static str) {
        let other_nodes = "run `greenlift programme holders` on the other nodes";
        let primary = "check the primary, then run `greenlift programme holders` again";
        match self {
            Partial::NotSupported => (
                "local only: the shared state cannot list holds (not supported)".into(),
                other_nodes,
            ),
            Partial::LocalOnly => (
                "local only: the shared state answered for this node only".into(),
                other_nodes,
            ),
            Partial::Unreachable(d) => (
                format!(
                    "local only: the primary did not answer (unreachable: {})",
                    escaped(d)
                ),
                primary,
            ),
            Partial::Refused(d) => (
                format!("local only: the primary refused ({})", escaped(d)),
                primary,
            ),
            Partial::Failed(d) => (
                format!("local only: the shared state failed ({})", escaped(d)),
                primary,
            ),
        }
    }
}

/// The merged list, and what is to be said about it on stderr.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct View {
    pub(crate) rows: Vec<Row>,
    pub(crate) complete: bool,
    /// Why the primary's list is missing or partial; `None` when it is whole.
    pub(crate) partial: Option<Partial>,
    pub(crate) conflicts: Vec<String>,
}

/// Splits the shared state's answer into its rows, whether it is whole,
/// and why not.
fn split(answer: Result<Holds, SharedStateError>) -> (Vec<Hold>, bool, Option<Partial>) {
    let error = match answer {
        Ok(holds) if holds.complete => return (holds.holds, true, None),
        Ok(holds) => return (holds.holds, false, Some(Partial::LocalOnly)),
        Err(error) if error.is_holds_unsupported() => {
            return (Vec::new(), false, Some(Partial::NotSupported))
        }
        Err(error) => error,
    };
    let partial = match error {
        SharedStateError::Refused { reason } => Partial::Refused(reason),
        SharedStateError::Unreachable { detail } => Partial::Unreachable(detail),
        other @ (SharedStateError::LeaseLost { .. }
        | SharedStateError::ClaimLost { .. }
        | SharedStateError::CasConflict { .. }
        | SharedStateError::SliceExhausted { .. }
        | SharedStateError::ExternalAbsent { .. }
        | SharedStateError::Home(_)
        | SharedStateError::Read { .. }
        | SharedStateError::SettingsWrite { .. }
        | SharedStateError::Invalid { .. }) => Partial::Failed(other.to_string()),
    };
    (Vec::new(), false, Some(partial))
}

/// Merge by (kind, resource): the primary's row wins and the claim file
/// fills only its `None` fields when the holders match (by id: a claim file
/// knows a session, not its principal kind); a differing holder keeps both
/// rows and says so. Under `task_scope` the primary's `task:<scope>` row is
/// what a claim file of this node names too.
pub(crate) fn merge(
    answer: Result<Holds, SharedStateError>,
    claims: Vec<Hold>,
    task_scope: Option<&str>,
) -> View {
    let (primary, complete, partial) = split(answer);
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
            Some(row)
                if row.hold.holder.id == claim.holder.id
                    || task_scope
                        .is_some_and(|scope| row.hold.holder == Principal::task(scope)) =>
            {
                row.hold = filled(row.hold.clone(), &claim);
            }
            Some(row) => {
                conflicts.push(format!(
                    "{} is held by {} in the primary and by {} in a claim file",
                    escaped(&key(&claim.resource)),
                    escaped(&row.hold.holder.id),
                    escaped(&claim.holder.id)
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
    rows.sort_by_cached_key(|row| (row.hold.kind, key(&row.hold.resource), row.source_rank()));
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

/// The primary's hold with the fields it left empty taken from the claim
/// file's.
fn filled(mut primary: Hold, claim: &Hold) -> Hold {
    if primary.node.is_none() {
        primary.node.clone_from(&claim.node);
    }
    primary.epoch = primary.epoch.or(claim.epoch);
    primary.acquired_at = primary.acquired_at.or(claim.acquired_at);
    primary.renewed_at = primary.renewed_at.or(claim.renewed_at);
    primary.expires_at = primary.expires_at.or(claim.expires_at);
    primary
}

/// Each claim file's path key with its repository's shared key. A repository
/// whose origin names none, or cannot be read (said on stderr), keeps its
/// path key.
fn shared_keys(repos: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let gate = Gate::for_open_files();
    repos
        .iter()
        .filter_map(
            |(path_key, repo)| match shared_repo_key_at(&gate, Path::new(repo)) {
                Ok(shared) => shared.map(|shared| (path_key.clone(), shared)),
                Err(error) => {
                    eprintln!(
                        "greenlift: warning: could not read the origin of {}: {}",
                        escaped(repo),
                        escaped(&error.to_string())
                    );
                    None
                }
            },
        )
        .collect()
}

/// The claim files' ticket holds, named as the primary names them, so
/// [`merge`] pairs the two.
fn under_shared_keys(claims: Vec<Hold>, keys: &BTreeMap<String, String>) -> Vec<Hold> {
    claims
        .into_iter()
        .map(|mut hold| {
            if let ResourceId::Ticket { repo_key, .. } = &mut hold.resource {
                if let Some(shared) = keys.get(repo_key) {
                    repo_key.clone_from(shared);
                }
            }
            hold
        })
        .collect()
}

/// The resource without its kind, which has a column of its own.
fn key(resource: &ResourceId) -> String {
    match resource {
        ResourceId::Seat { node, dispatch } => format!("{node}/{dispatch}"),
        ResourceId::Ticket { repo_key, slug, id } => format!("{repo_key}/{slug}/{id}"),
        ResourceId::Intent(id) => id.clone(),
        ResourceId::Decision(run) => run.to_string(),
        ResourceId::Event {
            repo_key,
            slug,
            key,
        } => format!("{repo_key}/{slug}/{key}"),
    }
}

fn kind_name(kind: HoldKind) -> &'static str {
    match kind {
        HoldKind::Seat => "seat",
        HoldKind::Ticket => "ticket",
        HoldKind::Intent => "intent",
        HoldKind::Event => "event",
        HoldKind::Decision => "decision",
    }
}

/// A field with its control characters (tab and newline included) escaped,
/// so one row stays one line.
pub(super) fn escaped(text: &str) -> String {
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

/// Whether the text view starts with its column names: on a terminal only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Header {
    Shown,
    Omitted,
}

pub(crate) fn render_text(view: &View, header: Header) -> String {
    if view.rows.is_empty() {
        return "no holds\n".to_string();
    }
    let mut out = String::new();
    if header == Header::Shown {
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

/// The `--json` object. `skipped` names the claim files (or programme
/// directories) that could not be read, so a reader of stdout alone sees
/// them too.
pub(crate) fn render_json(view: &View, skipped: &[String]) -> Result<Value, serde_json::Error> {
    let mut holds = Vec::with_capacity(view.rows.len());
    for row in &view.rows {
        let mut hold_json = serde_json::to_value(&row.hold)?;
        hold_json["key"] = json!(key(&row.hold.resource));
        hold_json["source"] = json!(row.source.as_str());
        holds.push(hold_json);
    }
    let partial = view
        .partial
        .as_ref()
        .map(|p| json!({"kind": p.kind(), "detail": p.detail()}));
    Ok(json!({
        "holds": holds,
        "complete": view.complete,
        "partial": partial,
        "skipped": skipped,
    }))
}

fn fail(format: Format, error: &CliError) -> CliOutcome {
    let outcome = error.outcome();
    let message = error.to_string();
    print_error_object(format, &outcome, &message);
    eprintln!("greenlift: {message}");
    eprintln!("next: greenlift programme holders --help");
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
        eprintln!(
            "greenlift: warning: skipped an unreadable claim file or programme directory: {}",
            escaped(name)
        );
    }
    let claims = match state.selection() {
        Selection::Local => local.holds,
        Selection::External => under_shared_keys(local.holds, &shared_keys(&local.repos)),
    };
    let view = merge(
        holds_within(&state, HOLDS_WAIT),
        claims,
        state.task_scope().as_deref(),
    );
    for conflict in &view.conflicts {
        eprintln!("greenlift: warning: conflict: {conflict}");
    }
    if let Some(partial) = &view.partial {
        let (warning, next) = partial.warning();
        eprintln!("greenlift: warning: {warning}");
        eprintln!("next: {next}");
    }
    let text = match format {
        Format::Json => {
            let document =
                render_json(&view, &local.unreadable).map_err(|e| CliError::Operational {
                    operation: "rendering the holds as JSON",
                    cause: Box::new(e),
                })?;
            format!("{document}\n")
        }
        Format::Text => {
            let header = if std::io::stdout().is_terminal() {
                Header::Shown
            } else {
                Header::Omitted
            };
            render_text(&view, header)
        }
    };
    print_stdout(&text)?;
    Ok(CliOutcome::Accepted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use greenlift::shared_state::{Principal, HOLDS_UNSUPPORTED};
    use greenlift_core::ids::RunId;

    fn ticket(id: &str, holder: &str) -> Hold {
        Hold::new(
            ResourceId::Ticket {
                repo_key: "r".into(),
                slug: "s".into(),
                id: id.into(),
            },
            Principal::operator(holder),
        )
    }

    #[test]
    fn a_claim_file_under_the_shared_key_merges_with_the_primarys_row() {
        let shared = BTreeMap::from([("r".to_string(), "owner:name".to_string())]);
        let claims = under_shared_keys(vec![ticket("t1", "one")], &shared);
        let primary = under_shared_keys(vec![ticket("t1", "one")], &shared);
        let view = merge(Ok(Holds::new(primary, true)), claims, None);
        assert_eq!(view.rows.len(), 1, "{view:?}");
        assert_eq!(key(&view.rows[0].hold.resource), "owner:name/s/t1");
    }

    #[test]
    fn the_same_hold_in_both_sources_is_one_row_and_the_primary_wins() {
        let primary = ticket("t1", "a").with_epoch(7);
        let claim = ticket("t1", "a").with_node("n1").with_renewed_at(50);
        let view = merge(Ok(Holds::new(vec![primary], true)), vec![claim], None);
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
            None,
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
            None,
        );
        assert_eq!(unsupported.partial, Some(Partial::NotSupported));
        assert!(!unsupported.complete);
        let other = merge(
            Err(SharedStateError::Refused {
                reason: "other".into(),
            }),
            vec![],
            None,
        );
        assert_eq!(other.partial, Some(Partial::Refused("other".into())));
        assert!(other
            .partial
            .as_ref()
            .map(|p| p.warning().0)
            .is_some_and(|w| w.contains("refused (other)")));
        let down = merge(
            Err(SharedStateError::Unreachable {
                detail: "down".into(),
            }),
            vec![],
            None,
        );
        assert_eq!(down.partial, Some(Partial::Unreachable("down".into())));
    }

    #[test]
    fn a_holder_matches_by_id_whatever_its_kind() {
        let primary = Hold::new(
            ResourceId::Ticket {
                repo_key: "r".into(),
                slug: "s".into(),
                id: "t1".into(),
            },
            Principal::task("a"),
        );
        let view = merge(
            Ok(Holds::new(vec![primary], true)),
            vec![ticket("t1", "a")],
            None,
        );
        assert_eq!(view.rows.len(), 1);
        assert!(view.conflicts.is_empty());
    }

    #[test]
    fn a_task_row_and_this_nodes_claim_file_are_one_hold_under_its_scope() {
        let primary = Hold::new(ticket("t1", "a").resource, Principal::task("scope-1"));
        let merged = |scope| {
            merge(
                Ok(Holds::new(vec![primary.clone()], true)),
                vec![ticket("t1", "session-a")],
                scope,
            )
        };
        let view = merged(Some("scope-1"));
        assert_eq!(view.rows.len(), 1, "{view:?}");
        assert!(view.conflicts.is_empty(), "{view:?}");
        assert_eq!(merged(Some("other")).conflicts.len(), 1);
        assert_eq!(merged(None).conflicts.len(), 1);
    }

    #[test]
    fn a_conflict_escapes_control_characters() {
        let view = merge(
            Ok(Holds::new(vec![ticket("t1", "a")], true)),
            vec![ticket("t1", "b\u{1b}[2J\ngreenlift: fake")],
            None,
        );
        assert_eq!(view.conflicts.len(), 1);
        assert!(!view.conflicts[0].chars().any(char::is_control));
    }

    #[test]
    fn text_has_one_escaped_line_per_row_and_dashes_for_unknowns() {
        let view = merge(
            Ok(Holds::new(vec![], false)),
            vec![ticket("t\t1", "a")],
            None,
        );
        let text = render_text(&view, Header::Omitted);
        assert_eq!(text, "ticket\tr/s/t\\t1\ta\t-\t-\t-\t-\t-\tclaim-file\n");
        assert_eq!(
            render_text(
                &merge(Ok(Holds::new(vec![], true)), vec![], None),
                Header::Shown
            ),
            "no holds\n"
        );
        assert!(render_text(&view, Header::Shown).starts_with("kind\tkey\t"));
    }

    #[test]
    fn an_event_row_follows_an_intent_row_in_text_and_json() {
        let event = Hold::new(
            ResourceId::Event {
                repo_key: "r".into(),
                slug: "s".into(),
                key: "k".into(),
            },
            Principal::operator("a"),
        );
        let intent = Hold::new(ResourceId::Intent("z".into()), Principal::task("run-1"));
        let view = merge(Ok(Holds::new(vec![event, intent], true)), vec![], None);
        assert_eq!(
            render_text(&view, Header::Omitted),
            "intent\tz\trun-1\t-\t-\t-\t-\t-\tprimary\n\
             event\tr/s/k\ta\t-\t-\t-\t-\t-\tprimary\n"
        );
        let json = render_json(&view, &[]).expect("json");
        assert_eq!(json["holds"][1]["kind"], "event");
        assert_eq!(json["holds"][1]["key"], "r/s/k");
    }

    #[test]
    fn a_decision_row_is_rendered_last_in_text_and_json() {
        let decision = Hold::new(
            ResourceId::Decision(RunId::from_stored("run-1".to_string())),
            Principal::task("run-1"),
        )
        .with_acquired_at(0)
        .with_expires_at(600);
        let event = Hold::new(
            ResourceId::Event {
                repo_key: "r".into(),
                slug: "s".into(),
                key: "k".into(),
            },
            Principal::operator("a"),
        );
        let view = merge(Ok(Holds::new(vec![decision, event], true)), vec![], None);
        assert_eq!(
            render_text(&view, Header::Omitted),
            "event\tr/s/k\ta\t-\t-\t-\t-\t-\tprimary\n\
             decision\trun-1\trun-1\t-\t-\t1970-01-01T00:00:00Z\t-\t1970-01-01T00:10:00Z\tprimary\n"
        );
        let json = render_json(&view, &[]).expect("json");
        assert_eq!(json["holds"][1]["kind"], "decision");
        assert_eq!(json["holds"][1]["key"], "run-1");
        assert_eq!(json["holds"][1]["resource"]["decision"], "run-1");
        assert_eq!(json["holds"][1]["acquired_at"], 0);
        assert_eq!(json["holds"][1]["expires_at"], 600);
    }

    #[test]
    fn times_are_rfc3339_in_text_and_seconds_in_json() {
        let view = merge(
            Ok(Holds::new(vec![], false)),
            vec![ticket("t1", "a").with_renewed_at(86_400)],
            None,
        );
        assert!(render_text(&view, Header::Omitted).contains("1970-01-02T00:00:00Z"));
        let json = render_json(&view, &["r/s/bad".to_string()]).expect("json");
        assert_eq!(json["holds"][0]["renewed_at"], 86_400);
        assert_eq!(json["holds"][0]["acquired_at"], Value::Null);
        assert_eq!(json["partial"]["kind"], "local_only");
        assert_eq!(json["partial"]["detail"], Value::Null);
        assert_eq!(json["skipped"][0], "r/s/bad");
    }
}
