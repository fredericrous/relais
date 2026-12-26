//! `greenlift programme rename-ticket <slug> <stem|pair> [--name <new name>]`
//! (docs/plans/2026-12-18-ticket-id-allocator.md, Behaviour 3): gives a
//! ticket a fresh reserved id, moves its file and rewrites what names the
//! old stem. It never changes a remote branch or a pull request; when a
//! `prog/<slug>/<old-stem>` branch exists it prints the recipe that moves
//! the work.
//!
//! Stdout is `<old stem>\t<new stem>`. Exit codes are `new-ticket`'s, plus 24
//! when the ticket is not in the map.

use std::path::{Path, PathBuf};

use greenlift_core::git::git_command;
use greenlift_programme::programme::ids::{self, Request};
use greenlift_programme::programme::load;
use greenlift_programme::programme::rename::{
    migration_recipe, replace_stem, rewrite_blocked_by, rewrite_plan_keys,
};
use greenlift_programme::programme::words::word_pair;

use super::new_ticket::{failed, interrupted, raise_test_interrupt};
use super::signals::defer_signals;
use super::ticket::{name_slug, remote_name, repository_name, rev_parse_path, usage};
use super::{print_stdout, CliError, CliOutcome};

/// What `rename-ticket` was asked for.
pub(crate) struct RenameTicketArgs<'a> {
    pub(crate) slug: &'a str,
    pub(crate) ticket: &'a str,
    pub(crate) name: Option<&'a str>,
    pub(crate) dir: Option<&'a Path>,
    pub(crate) remote: Option<&'a str>,
}

/// The part of `stem` after its id: the words of a word id, the
/// `<letters><digits>` of a numbered one.
fn name_part(stem: &str) -> String {
    if let Some((adjective, noun)) = word_pair(stem) {
        let id_len = adjective.len() + 1 + noun.len();
        return stem[id_len..].trim_start_matches('-').to_string();
    }
    match stem.split_once('-') {
        Some((_, rest)) => rest.to_string(),
        None => stem.to_string(),
    }
}

fn heading_of(text: &str) -> Option<String> {
    text.lines()
        .find_map(|line| line.strip_prefix("# "))
        .map(|name| name.trim().to_string())
}

fn operational(operation: &'static str, cause: std::io::Error) -> CliError {
    CliError::Operational {
        operation,
        cause: Box::new(cause),
    }
}

/// Writes `text` over `path` when it differs from `before`; says whether it
/// wrote.
fn write_if_changed(path: &Path, before: &str, text: &str) -> Result<bool, CliError> {
    if before == text {
        return Ok(false);
    }
    greenlift_core::fsutil::write_atomic(path, text).map_err(|cause| CliError::Operational {
        operation: "programme rename-ticket: rewriting a file",
        cause: Box::new(cause),
    })?;
    Ok(true)
}

/// Every `.md` file under `dir`, recursively; absent `dir` lists nothing.
fn markdown_files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&next) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|ext| ext == "md") {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

/// The refs that name the branch `prog/<slug>/<stem>`, locally or on a remote.
fn branch_refs(repo: &Path, slug: &str, stem: &str) -> Vec<String> {
    let branch = format!("prog/{slug}/{stem}");
    let Ok(output) = git_command(repo)
        .args([
            "for-each-ref",
            "--format=%(refname)",
            "refs/heads",
            "refs/remotes",
        ])
        .output()
    else {
        return Vec::new();
    };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|name| {
            name.strip_prefix("refs/heads/") == Some(branch.as_str())
                || name
                    .strip_prefix("refs/remotes/")
                    .and_then(|rest| rest.split_once('/'))
                    .is_some_and(|(_, tail)| tail == branch)
        })
        .map(str::to_string)
        .collect()
}

fn move_file(repo: &Path, from: &Path, to: &Path) -> Result<(), CliError> {
    let moved = git_command(repo)
        .arg("mv")
        .arg(from)
        .arg(to)
        .output()
        .is_ok_and(|output| output.status.success());
    if moved {
        return Ok(());
    }
    // An untracked ticket (not yet added) has no index entry to move.
    std::fs::rename(from, to)
        .map_err(|cause| operational("programme rename-ticket: moving the file", cause))
}

/// Sets the ticket's `# ` heading to `name`.
fn retitle(path: &Path, name: &str) -> Result<(), CliError> {
    let text = std::fs::read_to_string(path)
        .map_err(|cause| operational("programme rename-ticket: reading the ticket", cause))?;
    let retitled = text
        .lines()
        .map(|line| {
            if line.starts_with("# ") {
                format!("# {name}")
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + if text.ends_with('\n') { "\n" } else { "" };
    write_if_changed(path, &text, &retitled)?;
    Ok(())
}

/// Rewrites the old stem in `map.md` and in every ticket's `blocked_by`.
fn rewrite_references(programme_dir: &Path, old: &str, new: &str) -> Result<(), CliError> {
    for ticket in markdown_files(programme_dir) {
        let is_map = ticket.file_name().is_some_and(|name| name == "map.md");
        let before = std::fs::read_to_string(&ticket)
            .map_err(|cause| operational("programme rename-ticket: reading a ticket", cause))?;
        let after = if is_map {
            replace_stem(&before, old, new)
        } else {
            rewrite_blocked_by(&before, old, new)
        };
        write_if_changed(&ticket, &before, &after)?;
    }
    Ok(())
}

/// Rewrites exact `ticket:` keys naming the old stem in `docs/plans`.
fn rewrite_plans(
    repo: &Path,
    repo_name: &str,
    slug: &str,
    old: &str,
    new: &str,
) -> Result<(), CliError> {
    let old_key = format!("{repo_name}:{slug}/{old}");
    let new_key = format!("{repo_name}:{slug}/{new}");
    for plan in markdown_files(&repo.join("docs").join("plans")) {
        let before = std::fs::read_to_string(&plan)
            .map_err(|cause| operational("programme rename-ticket: reading a plan", cause))?;
        let after = rewrite_plan_keys(&before, &old_key, &new_key);
        if write_if_changed(&plan, &before, &after)? {
            eprintln!("greenlift: rewrote the ticket key in {}", plan.display());
        }
    }
    Ok(())
}

pub(crate) fn rename_ticket_command(args: &RenameTicketArgs<'_>) -> Result<CliOutcome, CliError> {
    let base = match args.dir {
        Some(dir) => dir.to_path_buf(),
        None => std::env::current_dir().map_err(CliError::Cwd)?,
    };
    let repo = rev_parse_path(&base, "--show-toplevel")?;
    let common_dir = rev_parse_path(&base, "--git-common-dir")?;
    let programme_dir = repo.join("docs").join("programmes").join(args.slug);
    let existing =
        load::branch_ticket_ids(&repo, args.slug).map_err(|error| CliError::Operational {
            operation: "programme rename-ticket: listing the tickets",
            cause: Box::new(error),
        })?;
    let old =
        match super::resolve_ticket_id(args.slug, args.ticket, existing.iter().map(String::as_str))
        {
            Ok(stem) => stem,
            Err(outcome) => return Ok(outcome),
        };
    if !existing.contains(&old) {
        eprintln!(
            "greenlift: {}",
            super::unresolved_message(args.slug, args.ticket, &load::Unresolved::NoMatch)
        );
        return Ok(CliOutcome::NoSuchTicket);
    }
    let old_path = programme_dir.join(format!("{old}.md"));
    let old_text = std::fs::read_to_string(&old_path)
        .map_err(|cause| operational("programme rename-ticket: reading the ticket", cause))?;
    let new_name = args.name.map(str::trim).map(str::to_string);
    let name_slug = match &new_name {
        Some(name) => {
            let slug = name_slug(name);
            if slug.is_empty() {
                return Err(usage("--name needs at least one letter or digit"));
            }
            slug
        }
        None => match name_part(&old) {
            kept if !kept.is_empty() => kept,
            _ => name_slug(&heading_of(&old_text).unwrap_or_default()),
        },
    };
    if name_slug.is_empty() {
        return Err(usage("the ticket has no name to keep: pass --name"));
    }
    let record_name = new_name
        .clone()
        .or_else(|| heading_of(&old_text))
        .unwrap_or_else(|| name_slug.clone());
    let remote = remote_name(args.remote, std::env::var("GREENLIFT_REMOTE").ok());
    let session = greenlift::coordinator::resolve_session().id;
    let date = chrono::Local::now().format("%Y-%m-%d").to_string();
    let seed = std::env::var(ids::SEED_VARIABLE).ok();
    let request = Request {
        repo: &repo,
        remote: &remote,
        slug: args.slug,
        name_slug: &name_slug,
        name: &record_name,
        session: &session,
        date: &date,
    };
    defer_signals("programme rename-ticket: handling signals")?;
    if let Some(outcome) = interrupted(None) {
        return Ok(outcome);
    }
    let reserved = match ids::reserve(
        &request,
        &mut ids::generator(seed.as_deref()),
        &mut ids::generator(None),
    ) {
        Ok(reserved) => reserved,
        Err(failure) => {
            if let Some(outcome) = interrupted(None) {
                return Ok(outcome);
            }
            return failed(failure, "rename-ticket", &remote, None, args.slug);
        }
    };
    raise_test_interrupt();
    let new = format!("{}-{name_slug}", reserved.pair);
    let new_path = programme_dir.join(format!("{new}.md"));
    let repo_name = repository_name(&common_dir);
    let rewritten = move_file(&repo, &old_path, &new_path)
        .and_then(|()| match &new_name {
            Some(name) => retitle(&new_path, name),
            None => Ok(()),
        })
        .and_then(|()| rewrite_references(&programme_dir, &old, &new))
        .and_then(|()| rewrite_plans(&repo, &repo_name, args.slug, &old, &new));
    if let Err(error) = rewritten {
        eprintln!(
            "greenlift: the rename stopped after reserving {new}: old stem {old}, new reserved stem {new}; finish the rename by hand"
        );
        return Err(error);
    }
    if let Some(outcome) = interrupted(Some((&reserved.pair, &new_path))) {
        return Ok(outcome);
    }
    if !branch_refs(&repo, args.slug, &old).is_empty() {
        eprintln!("{}", migration_recipe(args.slug, &old, &new, &remote));
    }
    eprintln!(
        "rename-ticket slug={} tries={} outcome=ok",
        args.slug, reserved.tries
    );
    print_stdout(&format!("{old}\t{new}\n"))?;
    Ok(CliOutcome::Accepted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_a_stem_is_what_follows_its_id() {
        assert_eq!(name_part("amber-otter-fix-it"), "fix-it");
        assert_eq!(name_part("amber-otter"), "");
        assert_eq!(name_part("f217-fix-it"), "fix-it");
        assert_eq!(name_part("custom-ticket"), "ticket");
    }
}
