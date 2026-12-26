//! `greenlift trust`: showing and recording the repository grant (in machine.toml,
//! or on the shared primary under `shared_state = "external"`).

use super::ctx::load_repo_policy;
use super::ctx::machine_of;
use super::ctx::open_ledger;
use super::ctx::out_line;
use super::ctx::out_text;
use super::ctx::print_document;
use super::decision_record::print_refusal;
use super::decision_record::print_refusal_with;
use super::outcome::operational;
use super::outcome::CliError;
use super::outcome::CliOutcome;
use super::plan::command_change;
use super::plan::Seeing;
use super::programme::Format;
use super::GrantScope;
use super::GrantSource;
use super::TrustCommand;
use greenlift::shared_state::Selection;
use greenlift_core::paths;
use greenlift_ledger::Ledger;
use greenlift_policy::policy::RepoIdentity;
use greenlift_policy::policy::RepoPolicy;
use greenlift_routing::trust::RecordedOn;

/// Where a grant is recorded, from the state's selection (an-t33): the one
/// place the command maps the built state's `Selection` onto `RecordedOn`.
fn recorded_on(selection: Selection) -> RecordedOn {
    match selection {
        Selection::Local => RecordedOn::MachineSettings,
        Selection::External => RecordedOn::SharedPrimary,
    }
}

/// The result sentence of `trust grant` (stdout: it is what was asked).
fn grant_line(
    place: RecordedOn,
    scope: &str,
    key: &str,
    settings_path: &std::path::Path,
    granted: greenlift::shared_state::SettingsWrite,
) -> String {
    match (granted.written, place) {
        (true, RecordedOn::MachineSettings) => format!(
            "trust grant: {scope} {key} recorded in {}",
            settings_path.display()
        ),
        (false, RecordedOn::MachineSettings) => format!(
            "trust grant: {scope} {key} was already in {}",
            settings_path.display()
        ),
        (true, RecordedOn::SharedPrimary) => {
            format!("trust grant: {scope} {key} recorded on the shared primary")
        }
        (false, RecordedOn::SharedPrimary) => {
            format!("trust grant: {scope} {key} was already on the shared primary")
        }
    }
}

pub(crate) fn trust_command(cmd: TrustCommand) -> Result<CliOutcome, CliError> {
    let (root, policy) = load_repo_policy()?;
    // One state for the machine read and the grant's write (an-t29).
    let shared = super::ctx::shared_state()?;
    let machine = machine_of(&*shared)?;
    let machine_path = paths::machine_settings_path().map_err(CliError::Home)?;
    // Where grants live, from the state already built: no second read of
    // machine.toml that an edit between the two could make disagree.
    let place = recorded_on(shared.selection());
    let identity = greenlift_verify::repo::identity(&root);
    let repo_key = greenlift_policy::policy::repo_key(&identity);
    match cmd {
        TrustCommand::Show {
            json,
            mark_reported,
        } => {
            // Without `--mark-reported` this is read-only: the ledger is
            // consulted only if it already exists, so `show` never creates
            // the state directory.
            let previous = previous_grant_steps(&repo_key);
            let mut shown = greenlift_routing::trust::show(
                &policy,
                &identity,
                &machine,
                machine_path,
                place,
                previous.as_deref(),
            );
            // Only the caller that tells the person records the change as said.
            let seeing = if mark_reported {
                Seeing::Reporting
            } else {
                Seeing::Reading
            };
            shown.pending_change = match (command_change(&repo_key, &policy, seeing), seeing) {
                (Ok(change), _) => change,
                (Err(unreported), Seeing::Reading) => {
                    eprintln!("greenlift trust show: warning: {unreported}");
                    None
                }
                (Err(unreported), Seeing::Reporting) => {
                    print_refusal(
                        "greenlift trust show --mark-reported",
                        Format::from_json_flag(json),
                        &CliOutcome::OperationalFailure,
                        &unreported.to_string(),
                    );
                    return Ok(CliOutcome::OperationalFailure);
                }
            };
            if json {
                print_document(&shown)?;
            } else {
                out_text!("{}", trust_show_text(&shown));
            }
            Ok(CliOutcome::Accepted)
        }
        TrustCommand::Grant {
            key,
            reviewed_by,
            note,
            source,
            json,
        } => {
            let shown = greenlift_routing::trust::show(
                &policy,
                &identity,
                &machine,
                machine_path.clone(),
                place,
                None,
            );
            if reviewed_by.trim().is_empty() {
                print_refusal(
                    "greenlift trust grant",
                    Format::from_json_flag(json),
                    &CliOutcome::InvalidInput,
                    "--reviewed-by is empty; name who reviewed the commands",
                );
                return Ok(CliOutcome::InvalidInput);
            }
            let record = greenlift_policy::policy::TrustGrant {
                granted_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                reviewed_by: reviewed_by.clone(),
                note,
                repo: Some(identity.label().to_string()),
            };
            let (granted, recorded_key, scope) = match key {
                None => (
                    super::ctx::write_settings_of(
                        &*shared,
                        &greenlift::shared_state::SettingsEdit::GrantRepository {
                            repo_key: repo_key.clone(),
                            record: record.clone(),
                        },
                    )?,
                    repo_key.clone(),
                    GrantScope::Repository,
                ),
                Some(key) => {
                    if key != shown.grant_key {
                        print_refusal_with(
                            "greenlift trust grant",
                            Format::from_json_flag(json),
                            &CliOutcome::StaleGrantKey,
                            &format!(
                                "refused (stale_grant_key): {key} is not this policy's key; \
                                 greenlift.toml changed since it was shown. The current key is {}; \
                                 review it with `greenlift trust show`",
                                shown.grant_key
                            ),
                            &[
                                ("code", serde_json::json!("stale_grant_key")),
                                ("current_key", serde_json::json!(shown.grant_key)),
                            ],
                        );
                        return Ok(CliOutcome::StaleGrantKey);
                    }
                    eprintln!(
                        "greenlift trust grant: --key is deprecated: it grants this exact policy \
                         only. `greenlift trust grant --reviewed-by <name>` trusts the repository \
                         once"
                    );
                    (
                        super::ctx::write_settings_of(
                            &*shared,
                            &greenlift::shared_state::SettingsEdit::GrantTrust {
                                key: key.clone(),
                                record: record.clone(),
                            },
                        )?,
                        key,
                        GrantScope::Legacy,
                    )
                }
            };
            let granted = match granted {
                Ok(granted) => granted,
                Err(e) => {
                    print_refusal(
                        "greenlift trust grant",
                        Format::from_json_flag(json),
                        &CliOutcome::OperationalFailure,
                        &e.to_string(),
                    );
                    return Ok(CliOutcome::OperationalFailure);
                }
            };
            // The grant is saved now (machine.toml, or the shared primary
            // under `external`); the ledger row is its audit
            // trail and the base of the next question's change marks, and a
            // repository grant also starts the declaration the command
            // warning compares against. A ledger that cannot take it is
            // said, not turned into a failed grant: the grant stands
            // either way.
            if granted.written {
                if let Err(e) = record_grant(&GrantRecord {
                    shown: &shown,
                    key: &recorded_key,
                    repo_key: &repo_key,
                    identity: &identity,
                    reviewed_by: &reviewed_by,
                    source,
                    scope,
                    policy: &policy,
                }) {
                    eprintln!(
                        "greenlift trust grant: warning: the grant is saved, but this node's ledger \
                         did not log it ({e}); the next question will not mark what changed"
                    );
                }
            }
            let written = granted.written;
            if json {
                print_document(&serde_json::json!({
                    "code": if written { "granted" } else { "already_granted" },
                    "scope": scope.as_str(),
                    "grant_key": recorded_key,
                    "machine_settings": machine_path,
                    "recorded_on": place,
                }))?;
            } else {
                out_line!(
                    "{}",
                    grant_line(place, scope.as_str(), &recorded_key, &machine_path, granted)
                );
            }
            Ok(CliOutcome::Accepted)
        }
        TrustCommand::Holdouts {
            accept,
            sha,
            fingerprint,
            source,
            json,
        } => trust_holdouts(
            &root,
            &machine,
            accept
                .as_deref()
                .zip(sha.as_deref())
                .zip(fingerprint.as_deref()),
            source,
            super::programme::Format::from_json_flag(json),
        ),
    }
}

/// `greenlift trust holdouts`: review every holdout the store declares for this
/// repository, or confirm one at the exact commit and fingerprint reviewed.
fn trust_holdouts(
    root: &std::path::Path,
    machine: &greenlift_policy::policy::MachineSettings,
    accept: Option<((&str, &str), &str)>,
    source: super::GrantSource,
    format: super::programme::Format,
) -> Result<CliOutcome, CliError> {
    let json = format == super::programme::Format::Json;
    let repo = greenlift_verify::repo::main_checkout_name(root).unwrap_or_default();
    let cache =
        greenlift::runner::holdout_root(&paths::runs_dir().map_err(CliError::Home)?).join("cache");
    let view = match greenlift_admission::holdout::discover(
        &machine.holdouts,
        &repo,
        &cache,
        &format!("trust-{}", std::process::id()),
    ) {
        Ok(view) => view,
        Err(invalid) => {
            print_refusal(
                "greenlift trust holdouts",
                format,
                &CliOutcome::Blocked,
                &invalid.to_string(),
            );
            return Ok(CliOutcome::Blocked);
        }
    };
    if let Some(cause) = &view.unread {
        print_refusal(
            "greenlift trust holdouts",
            format,
            &CliOutcome::OperationalFailure,
            &format!("the holdout store could not be read: {cause}"),
        );
        return Ok(CliOutcome::OperationalFailure);
    }
    let store = machine.holdouts.store.clone().unwrap_or_default();
    let ledger = open_ledger()?;
    let mut shadowed: std::collections::BTreeSet<String> = machine
        .holdouts
        .repos
        .get(&repo)
        .map(|named| named.keys().cloned().collect())
        .unwrap_or_default();
    if let Some(off) = machine.holdouts.disabled.get(&repo) {
        shadowed.extend(off.iter().cloned());
    }
    if let Some(((name, sha), fingerprint)) = accept {
        if shadowed.contains(name) {
            print_refusal(
                "greenlift trust holdouts",
                format,
                &CliOutcome::Blocked,
                &format!(
                    "`{name}` is shadowed by a machine.toml table; the store's declaration does \
                     not run, so there is nothing to confirm"
                ),
            );
            return Ok(CliOutcome::Blocked);
        }
        let snapshot = match greenlift_admission::holdout::accept(&view, name, sha, fingerprint) {
            Ok(snapshot) => snapshot,
            Err(refusal) => {
                print_refusal_with(
                    "greenlift trust holdouts",
                    format,
                    &CliOutcome::Blocked,
                    &format!("refused: {refusal}"),
                    &[
                        ("code", serde_json::json!("stale_holdout_review")),
                        ("detail", serde_json::json!(refusal.to_string())),
                    ],
                );
                return Ok(CliOutcome::Blocked);
            }
        };
        let snapshot_json =
            operational(serde_json::to_string(&snapshot), "rendering the snapshot")?;
        operational(
            ledger.confirm_holdout(&greenlift_ledger::ConfirmationRecord {
                store: &store,
                repo: &repo,
                name,
                fingerprint: &snapshot.fingerprint,
                store_sha: &snapshot.store_sha,
                snapshot_json: &snapshot_json,
                confirmed_via: source.as_str(),
            }),
            "recording the confirmation",
        )?;
        if json {
            print_document(&serde_json::json!({
                "code": "confirmed",
                "name": name,
                "store_sha": snapshot.store_sha,
                "fingerprint": snapshot.fingerprint,
            }))?;
        } else {
            eprintln!(
                "trust holdouts: `{name}` confirmed at {} ({})",
                snapshot.store_sha, snapshot.fingerprint
            );
        }
        return Ok(CliOutcome::Accepted);
    }
    let mut confirmed = std::collections::BTreeMap::new();
    for name in view.declared.keys() {
        if let Some(held) = operational(
            ledger.holdout_confirmation(&store, &repo, name),
            "reading the confirmations",
        )? {
            confirmed.insert(name.clone(), held);
        }
    }
    let reviews = match greenlift_admission::holdout::review(&view, &shadowed, &confirmed) {
        Ok(reviews) => reviews,
        Err(failed) => {
            print_refusal(
                "greenlift trust holdouts",
                format,
                &CliOutcome::Blocked,
                &failed.to_string(),
            );
            return Ok(CliOutcome::Blocked);
        }
    };
    if json {
        print_document(&reviews)?;
        return Ok(CliOutcome::Accepted);
    }
    if reviews.is_empty() {
        out_line!("trust holdouts: the store declares no holdout for {repo}");
    }
    for review in &reviews {
        for line in operational(
            greenlift_routing::trust::holdout_review_lines(review),
            "rendering the review",
        )? {
            out_line!("{line}");
        }
    }
    Ok(CliOutcome::Accepted)
}

/// The steps the latest recorded grant for this repository authorized,
/// when the ledger exists and holds one. Best effort: a ledger that
/// cannot be read only costs the change marks.
pub(crate) fn previous_grant_steps(repo_key: &str) -> Option<Vec<greenlift_routing::trust::Step>> {
    let path = paths::ledger_path().ok()?;
    if !path.exists() {
        return None;
    }
    let read = Ledger::open(&path)
        .map_err(|e| e.to_string())
        .and_then(|ledger| {
            ledger
                .latest_trust_grant_steps(repo_key)
                .map_err(|e| e.to_string())
        })
        .and_then(|json| match json {
            Some(json) => serde_json::from_str(&json)
                .map(Some)
                .map_err(|e| e.to_string()),
            None => Ok(None),
        });
    match read {
        Ok(steps) => steps,
        Err(e) => {
            eprintln!(
                "greenlift trust show: warning: the last grant could not be read from the ledger ({e}); \
                 changes are not marked"
            );
            None
        }
    }
}

/// The ledger row of a grant just written: who, from where, and the steps
/// it authorized.
pub(crate) struct GrantRecord<'a> {
    pub(crate) shown: &'a greenlift_routing::trust::Shown,
    pub(crate) key: &'a str,
    pub(crate) repo_key: &'a str,
    pub(crate) identity: &'a RepoIdentity,
    pub(crate) reviewed_by: &'a str,
    pub(crate) source: GrantSource,
    pub(crate) scope: GrantScope,
    pub(crate) policy: &'a RepoPolicy,
}

pub(crate) fn record_grant(grant: &GrantRecord<'_>) -> Result<(), CliError> {
    let GrantRecord {
        shown,
        key,
        repo_key,
        identity,
        reviewed_by,
        source,
        scope,
        policy,
    } = *grant;
    let steps = operational(
        serde_json::to_string(&shown.declaration.steps),
        "rendering the granted steps",
    )?;
    let ledger = open_ledger()?;
    operational(
        ledger.record_trust_grant(&greenlift_ledger::TrustGrantRecord {
            grant_key: key,
            repo_key,
            repo: identity.label(),
            reviewed_by,
            source: source.as_str(),
            steps_json: &steps,
        }),
        "recording the grant in the ledger",
    )?;
    match scope {
        // A repository grant starts the declaration the command warning
        // compares against, so the first change after it is the first said.
        GrantScope::Repository => {
            use greenlift_routing::trust::DeclarationStore;
            operational(
                greenlift_routing::trust::Recorder(&ledger)
                    .record(repo_key, &greenlift_routing::trust::commands_of(policy))
                    .map_err(std::io::Error::other),
                "recording the starting declaration in the ledger",
            )
        }
        // A legacy grant trusts one exact policy; the commands it covers
        // are its key, so there is no declaration to start.
        GrantScope::Legacy => Ok(()),
    }
}

/// `greenlift trust show` for a person: the key on a line of its own, then
/// the commands with their change marks, the models and integrations.
pub(crate) fn trust_show_text(shown: &greenlift_routing::trust::Shown) -> String {
    use greenlift_routing::trust::{display_argv, escape_display, Change};
    let mut out = String::new();
    match &shown.repository_grant {
        Some(grant) => out.push_str(&format!(
            "repository: granted {} by {}\n",
            escape_display(&grant.granted_at),
            escape_display(&grant.reviewed_by)
        )),
        None => out.push_str("repository: not granted\n"),
    }
    out.push_str(&format!(
        "identity: {}\n",
        escape_display(&shown.repository)
    ));
    out.push_str(&format!("grant key (legacy): {}\n", shown.grant_key));
    out.push_str(&format!(
        "status: {}\n",
        match (&shown.repository_grant, shown.granted) {
            (Some(_), _) => "granted (repository)",
            (None, true) => "granted (legacy grant for this exact policy)",
            (None, false) => "not granted",
        }
    ));
    match shown.recorded_on {
        RecordedOn::MachineSettings => out.push_str(&format!(
            "machine.toml: {} ($GREENLIFT_CONFIG_DIR, else ~/.config/greenlift)\n",
            shown.machine_settings.display()
        )),
        RecordedOn::SharedPrimary => {
            out.push_str("settings: the shared primary (shared_state = \"external\")\n");
            out.push_str(&format!(
                "selected in: {}\n",
                shown.machine_settings.display()
            ));
        }
    }
    out.push_str("commands greenlift would run:\n");
    let width = shown
        .declaration
        .steps
        .iter()
        .map(|step| step.kind.as_str().len())
        .max()
        .unwrap_or(5);
    for (i, step) in shown.declaration.steps.iter().enumerate() {
        let mark = match shown.changes.as_ref().map(|changes| changes[i]) {
            Some(Change::New) => '+',
            Some(Change::Changed) => '~',
            _ => ' ',
        };
        out.push_str(&format!(
            "{mark} {:width$}  {}  [{}]\n",
            step.kind.as_str(),
            display_argv(&step.argv),
            escape_display(&step.profile),
        ));
    }
    let models: Vec<String> = shown
        .declaration
        .models
        .iter()
        .map(|model| format!("{} {}", model.tier, escape_display(&model.id)))
        .collect();
    out.push_str(&format!("models: {}\n", models.join(" · ")));
    let integrations: Vec<String> = shown
        .declaration
        .integrations
        .iter()
        .map(|line| format!("{} ({})", line.name, line.mode))
        .collect();
    out.push_str(&format!(
        "integrations: {}\n",
        if integrations.is_empty() {
            "none".to_string()
        } else {
            integrations.join(" · ")
        }
    ));
    if let Some(change) = &shown.pending_change {
        out.push_str(&format!("{}\n", change.text()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use greenlift::shared_state::SettingsWrite;
    use std::path::Path;

    const WROTE: SettingsWrite = SettingsWrite {
        written: true,
        removed: false,
    };
    const KEPT: SettingsWrite = SettingsWrite {
        written: false,
        removed: false,
    };

    /// an-t31: under `external` the grant went to the primary, and the
    /// line says so instead of naming this node's settings file.
    #[test]
    fn a_grant_names_where_it_was_recorded() {
        let path = Path::new("/home/p/.config/greenlift/settings-file");
        let local = recorded_on(Selection::Local);
        let external = recorded_on(Selection::External);
        assert_eq!(
            grant_line(local, "repository", "k1", path, WROTE),
            "trust grant: repository k1 recorded in /home/p/.config/greenlift/settings-file"
        );
        assert_eq!(
            grant_line(local, "repository", "k1", path, KEPT),
            "trust grant: repository k1 was already in /home/p/.config/greenlift/settings-file"
        );
        assert_eq!(
            grant_line(external, "repository", "k1", path, WROTE),
            "trust grant: repository k1 recorded on the shared primary"
        );
        assert_eq!(
            grant_line(external, "repository", "k1", path, KEPT),
            "trust grant: repository k1 was already on the shared primary"
        );
    }

    /// an-t33: `trust show` names the shared primary under `external`, and
    /// its `--json` carries the same `recorded_on` as `trust grant`.
    #[test]
    fn show_names_where_settings_live() {
        let policy = greenlift_policy::policy::RepoPolicy::from_toml_str(
            "schema_version = 1\n[models.implementation]\nid = \"sonnet\"\n",
        )
        .expect("policy");
        let identity =
            greenlift_policy::policy::RepoIdentity::origin("git@example.invalid:me/r.git");
        let machine =
            greenlift_policy::policy::MachineSettings::from_toml_str("schema_version = 1\n")
                .expect("machine");
        let path = Path::new("/home/p/.config/greenlift/settings-file");
        let shown = |selection| {
            greenlift_routing::trust::show(
                &policy,
                &identity,
                &machine,
                path.to_path_buf(),
                recorded_on(selection),
                None,
            )
        };
        let local = shown(Selection::Local);
        let text = trust_show_text(&local);
        assert!(
            text.contains("machine.toml: /home/p/.config/greenlift/settings-file"),
            "{text}"
        );
        assert_eq!(
            serde_json::to_value(&local).expect("json")["recorded_on"],
            "machine_settings"
        );
        let external = shown(Selection::External);
        let text = trust_show_text(&external);
        assert!(text.contains("settings: the shared primary"), "{text}");
        assert!(!text.contains("machine.toml"), "{text}");
        assert!(
            text.contains("selected in: /home/p/.config/greenlift/settings-file"),
            "{text}"
        );
        assert_eq!(
            serde_json::to_value(&external).expect("json")["recorded_on"],
            "shared_primary"
        );
    }
}
