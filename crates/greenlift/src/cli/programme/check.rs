//! `greenlift programme check`, and the fetch and root helpers the read-only commands share.

use crate::cli::outcome::{CliError, CliOutcome};
use greenlift_programme::programme::analysis;
use greenlift_programme::programme::ids;
use greenlift_programme::programme::load::{self, main_checkout, Found, ProgrammeError, Source};
use greenlift_programme::programme::par::par_map;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::holders::escaped;
use super::{print_stdout, programme_error, Fetch, Format};

/// The id checks of `check`: each word-id ticket against its reservation
/// ref, and with `with_ref` each ticket the branch added against the ref it
/// was reserved under. Fetches the slug's refs first unless `fetch` says
/// not to; a fetch that fails leaves them unverified.
fn id_allocation_warnings(
    gate: &greenlift_programme::programme::gitgate::Gate,
    dir: &Path,
    fetch: Fetch,
    with_ref: Option<&str>,
) -> Result<analysis::IdAllocation, CliError> {
    let located = load::locate(gate, dir).map_err(programme_error)?;
    let own = load::branch_ticket_ids(&located.checkout, &located.slug).map_err(programme_error)?;
    let remote = "origin";
    let fetched = match fetch {
        Fetch::Origin if ids::remote_exists(&located.checkout, remote) => {
            match ids::fetch_reservations(&located.checkout, remote, &located.slug) {
                Ok(()) => analysis::Fetch::Done,
                Err(cause) => {
                    crate::cli::ctx::say(format_args!(
                        "greenlift: warning: cannot fetch the id refs of {remote}: {cause}"
                    ));
                    analysis::Fetch::NotDone
                }
            }
        }
        Fetch::Origin | Fetch::LastFetch => analysis::Fetch::NotDone,
    };
    let reservations =
        ids::read_reservations(&located.checkout, &located.slug).map_err(|cause| {
            CliError::Operational {
                operation: "programme check: reading the id refs",
                cause: cause.into(),
            }
        })?;
    let added = match with_ref {
        Some(rev) => {
            let base = load::merge_base(gate, &located.checkout, rev).map_err(programme_error)?;
            let on_base = load::ticket_stems_at(gate, &located.checkout, &located.slug, &base)
                .map_err(programme_error)?;
            let on_ref = load::ticket_stems_at(gate, &located.checkout, &located.slug, rev)
                .map_err(programme_error)?;
            Some(
                own.iter()
                    .filter(|stem| !on_base.contains(*stem) && !on_ref.contains(*stem))
                    .cloned()
                    .collect::<BTreeSet<String>>(),
            )
        }
        None => None,
    };
    Ok(analysis::id_allocation(
        &located.slug,
        &own,
        added.as_ref(),
        &reservations,
        fetched,
    ))
}

// holds-until: 2027-03-01 — this function is split into its read and its report once the fleet-orchestrator tickets settle
pub(crate) fn check_command(
    dir: &Path,
    format: Format,
    fetch: Fetch,
    with_ref: Option<&str>,
) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    if let Some(rev) = with_ref {
        if rev.is_empty() || rev.starts_with('-') {
            return Err(CliError::Usage {
                detail: format!(
                    "--with-ref `{rev}`: a ref is not empty and does not start with `-`"
                ),
            });
        }
    }
    let found = resolve_dir(gate, dir, fetch)?;
    let programme = found.load(gate).map_err(programme_error)?;
    let tag = ref_tag(&found.source);
    let mut problems = programme.problems(gate).map_err(programme_error)?;
    let duplicates = match with_ref {
        // The programme may be read from origin (the branch's work on it
        // being older), so the branch's own tickets come from the named
        // checkout's files, and git runs there, never in `dir`, which may
        // be absent on disk.
        Some(rev) => {
            let located = load::locate(gate, dir).map_err(programme_error)?;
            let own = load::branch_ticket_ids(&located.checkout, &located.slug)
                .map_err(programme_error)?;
            let from_ref =
                load::added_since_merge_base(gate, &located.checkout, &located.slug, rev)
                    .map_err(programme_error)?;
            analysis::duplicate_ids(&own, Some((&from_ref, rev)), dir)
        }
        None => {
            let own: BTreeSet<String> = programme
                .tickets
                .keys()
                .chain(&programme.unreadable)
                .cloned()
                .collect();
            analysis::duplicate_ids(&own, None, dir)
        }
    };
    // Under `--with-ref` the duplicates name the checkout's files, not the
    // ref's, so they carry no `(<ref>) ` tag.
    let duplicate_tag = match with_ref {
        Some(_) => "",
        None => tag.as_str(),
    };
    let print = |found: &[greenlift_programme::programme::model::Problem], tag: &str| {
        for problem in found {
            crate::cli::ctx::say(format_args!(
                "{}:{}: {tag}{}",
                dir.join(&problem.file).display(),
                problem.line,
                problem.message
            ));
        }
    };
    print(&problems, &tag);
    print(&duplicates, duplicate_tag);
    problems.extend(duplicates);
    if !problems.is_empty() {
        crate::cli::ctx::say(format_args!("{} problems", problems.len()));
    }
    let mut warnings = analysis::warnings(&programme.map, &programme.tickets);
    // Report-only here: they print as warnings and leave the exit code
    // alone. scripts/check-programmes.sh (the `programmes` CI job) is the gate.
    let allocation = id_allocation_warnings(gate, dir, fetch, with_ref)?;
    if allocation.unverified {
        // scripts/check-programmes.sh greps this line: keep its wording.
        crate::cli::ctx::say("unverified: id refs not fetched; run git fetch origin '+refs/programmes/ids/*:refs/programmes/ids/*'");
    }
    warnings.extend(allocation.problems);
    for warning in &warnings {
        crate::cli::ctx::say(format_args!(
            "{}:{}: {tag}warning: {}",
            dir.join(&warning.file).display(),
            warning.line,
            warning.message
        ));
    }
    note_missing_attributes(&found.checkout);
    if format == Format::Json {
        let rows = |found: &[greenlift_programme::programme::model::Problem]| -> Vec<Value> {
            found
                .iter()
                .map(|p| {
                    json!({
                        "path": dir.join(&p.file).display().to_string(),
                        "line": p.line,
                        "message": p.message,
                    })
                })
                .collect()
        };
        print_stdout(&format!(
            "{}\n",
            json!({
                "problems": rows(&problems),
                "warnings": rows(&warnings),
                "source": found.source.label(),
            })
        ))?;
    }
    Ok(if problems.is_empty() {
        CliOutcome::Accepted
    } else {
        CliOutcome::InvalidInput
    })
}

/// The stderr note, once per run, for a repository whose maps have no
/// `merge=` line in `.gitattributes`. An explicit other `merge=` value (the
/// `merge=text` opt-out) is a choice and gets no note. Not a problem: the
/// exit code is the caller's.
fn note_missing_attributes(checkout: &Path) {
    use greenlift_programme::programme::merge_driver as driver;
    // Outside a git work tree a rebase cannot happen: no note.
    let Some(root) = driver::work_tree_root(checkout) else {
        return;
    };
    if driver::attribute_in(&root) == driver::Attribute::Absent {
        crate::cli::ctx::say(format_args!(
            "greenlift: note: {} has no `{}` line in .gitattributes, so a rebase conflict on a map is not merged by the programme-map driver; run: {}",
            root.display(),
            driver::ATTRIBUTES_LINE,
            driver::FIX_COMMAND
        ));
    }
}

/// The directory `list` searches when `--root` is not given: the parent of
/// the current repository's main checkout, else the working directory itself.
pub(crate) fn default_root(
    gate: &greenlift_programme::programme::gitgate::Gate,
) -> Result<PathBuf, CliError> {
    let cwd = std::env::current_dir().map_err(CliError::Cwd)?;
    Ok(main_checkout(gate, &cwd)
        .ok()
        .and_then(|repo| repo.parent().map(Path::to_path_buf))
        .unwrap_or(cwd))
}

/// The directories a scan skipped because git ran out of file descriptors,
/// even alone after the git gate drained: said in one summary on stderr,
/// not one line each.
#[derive(Default)]
pub(super) struct OutOfFiles(Vec<PathBuf>);

impl OutOfFiles {
    /// Keeps `dir` when `error` is git out of file descriptors; `false`
    /// for any other error, which the caller reports as before.
    pub(super) fn took(&mut self, error: &ProgrammeError, dir: &Path) -> bool {
        let took = error.is_out_of_files();
        if took {
            self.0.push(dir.to_path_buf());
        }
        took
    }

    /// [`OutOfFiles::took`] for a load that failed as a [`CliError`]: its
    /// operational cause is the programme error.
    pub(super) fn took_cli(&mut self, error: &CliError, dir: &Path) -> bool {
        match error {
            CliError::Operational { cause, .. } => cause
                .downcast_ref::<ProgrammeError>()
                .is_some_and(|error| self.took(error, dir)),
            CliError::Home(_)
            | CliError::Cwd(_)
            | CliError::Locate(_)
            | CliError::Read { .. }
            | CliError::Invalid { .. }
            | CliError::Usage { .. }
            | CliError::NoDataset { .. }
            | CliError::Amend(_)
            | CliError::AppendPolicy { .. }
            | CliError::SharedStateAbsent { .. } => false,
        }
    }

    pub(super) fn extend(&mut self, dirs: &[PathBuf]) {
        self.0.extend_from_slice(dirs);
    }

    fn any(&self) -> bool {
        !self.0.is_empty()
    }

    /// The summary, once, when anything was skipped.
    pub(super) fn report(&self) {
        if self.any() {
            let summary = greenlift_programme::programme::gitgate::skipped_summary(
                &self.0,
                greenlift_programme::programme::gitgate::soft_limit(),
            );
            // `say` adds the last newline back.
            crate::cli::ctx::say(summary.strip_suffix('\n').unwrap_or(&summary));
        }
    }
}

/// Whether stderr is a terminal: progress lines go only there.
pub(super) fn stderr_is_terminal() -> bool {
    use std::io::IsTerminal;
    std::io::stderr().is_terminal()
}

/// Fetches origin in each of `repos` that has one, up to
/// [`PARALLEL`](greenlift_programme::programme::par::PARALLEL) at once, and names each failure on stderr, in
/// repository order, before anything else is printed (SPEC §31). A
/// failure leaves the last fetch to be read and never changes the exit code.
/// A fetch the signal ended did not fail: only its locks are spoken of, the
/// ones the sweep removed or could not and the ones it left.
/// Once a deferred signal is pending no fetch starts, and nothing more is
/// read, so a failure is named without what is done instead.
pub(super) fn fetch_all(gate: &greenlift_programme::programme::gitgate::Gate, repos: &[PathBuf]) {
    let pending = || greenlift_core::procs::interrupt::pending().is_some();
    if pending() {
        return;
    }
    let with_origin: Vec<&PathBuf> = repos.iter().filter(|r| load::has_origin(gate, r)).collect();
    // A signal that came while origins were read: nothing will be fetched.
    if with_origin.is_empty() || pending() {
        return;
    }
    if stderr_is_terminal() {
        let what = match with_origin.as_slice() {
            [one] => one.file_name().map_or_else(
                || one.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            ),
            many => format!("{} repositories", many.len()),
        };
        crate::cli::ctx::say(format_args!(
            "greenlift: fetching {what} (--no-fetch skips)"
        ));
    }
    let failures: Vec<(usize, load::FetchFailure)> = par_map(&with_origin, |repo| {
        load::fetch_origin(gate, repo, load::FETCH_BACKSTOP)
    })
    .into_iter()
    .enumerate()
    .filter_map(|(index, fetched)| fetched.err().map(|failure| (index, failure)))
    .collect();
    let stopping = pending();
    let reading = if stopping {
        ""
    } else {
        "; reading the last fetch"
    };
    let (mut out_of_files, mut cut, mut stopped) = (0, 0, 0);
    for (index, failure) in &failures {
        say_swept(with_origin[*index], failure);
        if matches!(failure.kind, load::FetchFailureKind::Interrupted) {
            stopped += 1;
            say_locks_left(with_origin[*index], &failure.locks, "stopped");
            continue;
        }
        if failure.is_out_of_files() {
            out_of_files += 1;
            continue;
        }
        // A fetch the budget cut fails the pass, whose failure says so once:
        // only the locks it left are named here.
        if failure.is_cut() {
            cut += 1;
            say_locks_left(with_origin[*index], &failure.locks, "cut short");
            continue;
        }
        crate::cli::ctx::say(format_args!(
            "greenlift: {}: fetch failed ({failure}){reading}",
            with_origin[*index].display()
        ));
    }
    // Out of file descriptors is one cause for them all: one line.
    if out_of_files > 0 {
        crate::cli::ctx::say(format_args!(
            "greenlift: {out_of_files} of {} fetches failed: too many open files \
             (raise ulimit -n){reading}",
            with_origin.len()
        ));
    }
    if !stopping && failures.len() > cut + stopped {
        crate::cli::ctx::say("greenlift: run with --no-fetch to skip fetching");
    }
}

/// Says what the sweep of a signalled fetch's ref locks did in `repo`.
fn say_swept(repo: &Path, failure: &load::FetchFailure) {
    let removed = (failure.removed > 0).then(|| {
        format!(
            "removed {} ref lock(s) the stopped fetch left",
            failure.removed
        )
    });
    let stay = failure
        .stay
        .iter()
        .map(|why| format!("a ref lock may stay: {why}"));
    let hint = (!failure.stay.is_empty()).then(|| {
        "if the next fetch fails with \"cannot lock ref\", remove the .lock file it names \
         once no git runs there"
            .to_string()
    });
    let lines: Vec<String> = removed.into_iter().chain(stay).chain(hint).collect();
    let head = format!("greenlift: {}: ", repo.display());
    for line in headed_lines(&head, &lines) {
        crate::cli::ctx::say(line);
    }
}

/// Names the lock files a fetch `how` (cut short, stopped) left in `repo`.
fn say_locks_left(repo: &Path, locks: &[PathBuf], how: &str) {
    if locks.is_empty() {
        return;
    }
    let named: Vec<String> = locks
        .iter()
        .map(|lock| lock.display().to_string())
        .collect();
    crate::cli::ctx::say(format_args!(
        "greenlift: {}: fetch {how}; lock left: {} (remove it if no git is running)",
        repo.display(),
        named.join(", ")
    ));
}

/// Locates `dir`, fetches its repository unless told not to, resolves
/// where to read it from (SPEC §31) and names on stderr what the
/// resolution set aside or skipped.
pub(super) fn resolve_dir(
    gate: &greenlift_programme::programme::gitgate::Gate,
    dir: &Path,
    fetch: Fetch,
) -> Result<Found, CliError> {
    let located = load::locate(gate, dir).map_err(programme_error)?;
    match fetch {
        Fetch::Origin => fetch_all(gate, std::slice::from_ref(&located.repo)),
        Fetch::LastFetch => {}
    }
    let resolved = load::resolve(gate, &located).map_err(programme_error)?;
    say_notes(&resolved.notes);
    say_notes(resolved.set_aside.as_slice());
    Ok(resolved.found)
}

/// Loads a listed programme, from the main checkout when the worktree that
/// held it was removed since, and names on stderr what that reading set aside.
pub(super) fn load_listed(
    gate: &greenlift_programme::programme::gitgate::Gate,
    found: &Found,
) -> Result<load::Programme, load::ProgrammeError> {
    let (programme, notes) = found.load_or_main(gate)?;
    say_notes(&notes);
    Ok(programme)
}

/// Names each of `notes` on stderr, every line of it headed `greenlift: `.
pub(super) fn say_notes(notes: &[String]) {
    for line in listed_lines(notes) {
        crate::cli::ctx::say(line);
    }
}

/// Each line of each note as a stderr line. A note can span lines, as git's
/// stderr or a path does; blank lines are dropped and a bare carriage return
/// ends a line, as in `drive::intake::prefixed`.
fn listed_lines(notes: &[String]) -> Vec<String> {
    headed_lines("greenlift: ", notes)
}

/// Each line of each note under `head`, by the rule of `listed_lines`: a
/// later line of a note keeps the whole head, so a line read alone still
/// names its command. A head can carry a directory's name, so its control
/// characters are escaped: a line break there would leave the rest bare. Each
/// line's are escaped after the split: a note can quote a path or git's
/// stderr, and an ESC there would reach the terminal.
pub(super) fn headed_lines<S: AsRef<str>>(head: &str, notes: &[S]) -> Vec<String> {
    let head = escaped(head);
    notes
        .iter()
        .flat_map(|note| note.as_ref().split(['\n', '\r']))
        .filter(|line| !line.trim().is_empty())
        .map(|line| format!("{head}{}", escaped(line)))
        .collect()
}

/// `(<ref>) ` before a message whose line numbers are the ref's, not the
/// files on disk; nothing when the files were read.
fn ref_tag(source: &Source) -> String {
    match source {
        Source::WorkingTree => String::new(),
        Source::Ref(rev) => format!("({rev}) "),
    }
}

#[cfg(test)]
mod listed_tests {
    use super::{headed_lines, listed_lines};

    #[test]
    fn every_line_of_a_note_is_prefixed() {
        let notes = vec![
            "one".to_string(),
            "first\nsecond\r\nthird\rfourth\n".to_string(),
        ];
        assert_eq!(
            listed_lines(&notes),
            [
                "greenlift: one",
                "greenlift: first",
                "greenlift: second",
                "greenlift: third",
                "greenlift: fourth"
            ]
        );
    }

    #[test]
    fn a_line_break_in_the_head_is_escaped() {
        for (head, shown) in [
            ("reap a\nb: ", r"reap a\nb: "),
            ("reap a\rb: ", r"reap a\rb: "),
        ] {
            assert_eq!(
                headed_lines(head, &["x\ny"]),
                [format!("{shown}x"), format!("{shown}y")]
            );
        }
    }

    #[test]
    fn control_characters_of_a_note_line_are_escaped() {
        let notes = ["p\u{1b}[2J\nq\tr\r\u{7}s".to_string()];
        let shown = [r"p\u{1b}[2J", r"q\tr", r"\u{7}s"];
        assert_eq!(
            headed_lines("reap a: ", &notes),
            shown.map(|line| format!("reap a: {line}"))
        );
        assert_eq!(
            listed_lines(&notes),
            shown.map(|line| format!("greenlift: {line}"))
        );
    }

    #[test]
    fn a_note_without_control_characters_is_kept_as_is() {
        let note = r"é\n \u{1b} b";
        assert_eq!(
            headed_lines("reap a: ", &[note]),
            [format!("reap a: {note}")]
        );
    }

    #[test]
    fn a_head_without_control_characters_is_kept_as_is() {
        let head = r"reap é\b: ";
        assert_eq!(headed_lines(head, &["x"]), [format!("{head}x")]);
    }
}
