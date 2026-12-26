//! `greenlift programme next`: the next ticket to take, and the paused and parked output.

use crate::cli::outcome::{CliError, CliOutcome};
use greenlift_programme::programme::claim;
use greenlift_programme::programme::load;
use greenlift_programme::programme::par::par_map;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::check::{default_root, OutOfFiles};
use super::claim_cli::{
    claim_outcome, claim_store, programme_state, shell_quote, skipped, SkipKind, Skipped,
};
use super::{now_unix, print_stdout, programme_error, Format};

// holds-until: 2027-03-01 — this function is split into its read and its report once the fleet-orchestrator tickets settle
pub(crate) fn next_command(
    from: Option<&str>,
    root: Option<&Path>,
    session: Option<&str>,
    format: Format,
) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let from = from
        .map(|spec| {
            spec.split_once(':')
                .filter(|(repo, slug)| !repo.is_empty() && !slug.is_empty())
                .ok_or_else(|| CliError::Usage {
                    detail: format!("--from {spec}: expected <repo>:<slug>"),
                })
        })
        .transpose()?;
    let root = match root {
        Some(root) => root.to_path_buf(),
        None => default_root(gate)?,
    };
    let store = claim_store()?;
    let now = now_unix();
    let today = chrono::Local::now().date_naive();
    let all = load::repositories(&root).map_err(programme_error)?;
    let holds = par_map(&all, |repo| load::may_hold_programmes(gate, repo));
    let repos: Vec<PathBuf> = all
        .into_iter()
        .zip(holds)
        .filter_map(|(repo, holds)| holds.then_some(repo))
        .collect();
    let mut load_failed = false;
    let mut founds = Vec::new();
    let mut out_of_files = OutOfFiles::default();
    for (repo, listed) in repos
        .iter()
        .zip(par_map(&repos, |repo| load::programmes_of(gate, repo)))
    {
        match listed {
            Ok(listed) => {
                for note in &listed.notes {
                    eprintln!("greenlift: {note}");
                }
                load_failed |= !listed.unreadable.is_empty() || !listed.out_of_files.is_empty();
                out_of_files.extend(&listed.out_of_files);
                founds.extend(listed.found);
            }
            Err(error) => {
                if !out_of_files.took(&error, repo) {
                    eprintln!("greenlift: {}: {error}", repo.display());
                }
                load_failed = true;
            }
        }
    }
    let mut states = Vec::new();
    let mut not_runnable: BTreeMap<(String, String), Skipped> = BTreeMap::new();
    for (found, state) in founds.iter().zip(par_map(&founds, |found| {
        programme_state(gate, found, &store, now)
    })) {
        match state {
            Ok((state, _, map, paused)) => {
                if let Some(skip) = skipped(
                    &state.slug,
                    &map,
                    paused.as_ref(),
                    &found.dir(),
                    &found.source,
                ) {
                    not_runnable.insert((state.repo.clone(), state.slug.clone()), skip);
                }
                states.push(state);
            }
            Err(error) => {
                if !out_of_files.took_cli(&error, &found.dir()) {
                    eprintln!("greenlift: {}: {error}", found.dir().display());
                }
                load_failed = true;
            }
        }
    }
    out_of_files.report();
    super::repos::say_absent(&root);
    let from_state = match from {
        Some((repo, slug)) => {
            let Some(position) = states
                .iter()
                .position(|state| state.repo == repo && state.slug == slug)
            else {
                if load_failed {
                    eprintln!(
                        "greenlift: --from {repo}:{slug}: its programme failed to load (see above)"
                    );
                    return Ok(CliOutcome::OperationalFailure);
                }
                return Err(CliError::Usage {
                    detail: format!(
                        "--from {repo}:{slug}: no such programme under {}",
                        root.display()
                    ),
                });
            };
            if let Some(skip) = not_runnable.get(&(repo.to_string(), slug.to_string())) {
                eprintln!("{}", skip.line);
                if skip.kind == SkipKind::Paused {
                    print_stdout(&paused_output(format))?;
                }
                return Ok(skip.outcome);
            }
            Some(states.remove(position))
        }
        None => None,
    };
    // The same command, without the deprecated `--claim`, so a pasted retry
    // reads for the same session.
    let retry = format!(
        "greenlift programme next{} --root {}{}{}",
        from.map_or_else(String::new, |(repo, slug)| format!(" --from {repo}:{slug}")),
        shell_quote(&root.to_string_lossy()),
        session.map_or_else(String::new, |id| format!(" --session {}", shell_quote(id))),
        match format {
            Format::Json => " --json",
            Format::Text => "",
        }
    );
    let chosen = match claim::next(&store, from_state.as_ref(), &states, today, now) {
        Ok(chosen) => chosen,
        Err(error) => return claim_outcome(error, &retry),
    };
    match chosen {
        claim::Next::Pick(pick) => {
            let out = match format {
                Format::Json => format!(
                    "{}\n",
                    json!({
                        "repo": pick.repo,
                        "slug": pick.slug,
                        "drive": true,
                        "ready": pick
                            .ready
                            .iter()
                            .map(|(id, name)| json!({"id": id, "name": name}))
                            .collect::<Vec<_>>(),
                        "claimed": false,
                    })
                ),
                Format::Text => format!(
                    "{} {} drive\t{}\n",
                    pick.repo,
                    pick.slug,
                    pick.ready
                        .iter()
                        .map(|(id, _)| id.as_str())
                        .collect::<Vec<_>>()
                        .join(" ")
                ),
            };
            print_stdout(&out)?;
            Ok(CliOutcome::Accepted)
        }
        claim::Next::Parked { .. } if load_failed && from.is_none() => {
            eprintln!("greenlift: not parking: a programme failed to load (see above)");
            Ok(CliOutcome::OperationalFailure)
        }
        claim::Next::Parked {
            next_due,
            elsewhere,
            unreadable,
        } => {
            for programme in &unreadable {
                eprintln!(
                    "greenlift: {} {}: {}",
                    programme.repo, programme.slug, programme.cause
                );
            }
            let invalid_elsewhere = not_runnable
                .values()
                .any(|skip| skip.kind == SkipKind::Invalid);
            let partial = load_failed || invalid_elsewhere || !unreadable.is_empty();
            if partial {
                eprintln!(
                    "greenlift: the ready-elsewhere list may be partial: a programme failed to load (see above)"
                );
            }
            print_stdout(&parked_output(next_due, &elsewhere, partial, format))?;
            for skip in not_runnable.values() {
                let shown = match skip.kind {
                    SkipKind::Invalid => true,
                    SkipKind::Proposed => from.is_none(),
                    SkipKind::Paused => true,
                    SkipKind::Finished => false,
                };
                if shown {
                    eprintln!("{}", skip.line);
                }
            }
            Ok(CliOutcome::Parked)
        }
    }
}

/// What `next --from` prints for a paused programme: `parked: paused`,
/// which wins over `next due`; with `--json`, one object.
fn paused_output(format: Format) -> String {
    match format {
        Format::Json => format!("{}\n", json!({"parked": true, "paused": true})),
        Format::Text => format!("{}\n", claim::Next::PAUSED_LINE),
    }
}

/// What `next` prints when it parks: the `parked: …` line, then one
/// `ready elsewhere: <repo>:<slug> (<n> ready)` line per programme the
/// person may start (ADR-0084); with `--json`, one object.
fn parked_output(
    next_due: Option<chrono::NaiveDate>,
    elsewhere: &[claim::Elsewhere],
    partial: bool,
    format: Format,
) -> String {
    match format {
        Format::Json => format!(
            "{}\n",
            json!({
                "parked": true,
                "next_due": next_due.map(|date| date.to_string()),
                "elsewhere": elsewhere
                    .iter()
                    .map(|programme| json!({
                        "repo": programme.repo,
                        "slug": programme.slug,
                        "ready": programme.ready,
                    }))
                    .collect::<Vec<_>>(),
                "elsewhere_partial": partial,
            })
        ),
        Format::Text => {
            use std::fmt::Write as _;
            let mut out = format!("{}\n", claim::Next::parked_line(next_due));
            for programme in elsewhere {
                writeln!(
                    out,
                    "ready elsewhere: {}:{} ({} ready)",
                    programme.repo, programme.slug, programme.ready
                )
                .expect("writing to a String cannot fail");
            }
            out
        }
    }
}
