//! The pass's main-CI guard: read the red, file the follow-up, hold the tickets.

use super::super::{pass_log, Pass};
use super::{
    claim_exclusively, outcome_of, read_lines, Filed, Guard, Outcome, RedRepo, RedState,
    RepairLookUpError, Unparsable, STALE_QUEUED_SECS, STUCK_SECS,
};
use greenlift_programme::programme::drive::{
    main_red_detail, main_red_key, main_red_prefix, short_sha, Event, EventKind, MainRedNote,
    RedMain,
};
use greenlift_programme::programme::load::{origin_project_mode, ProgrammeError, ProjectMode};
use greenlift_programme::programme::main_ci::{guard_setting, CacheWrites, GuardSource, Verdict};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// How a budget cut in the guard is named.
const CHECK_STEP: &str = "the main-red check";

impl Pass<'_> {
    /// The marker as it parses; an empty or unparsable one reads as absent,
    /// and is removed under [`Unparsable::Remove`] so it can be claimed. A
    /// failed removal is said, never dropped.
    fn read_filed(&self, path: &Path, unparsable: Unparsable) -> Option<Filed> {
        let text = std::fs::read_to_string(path).ok()?;
        let parsed = Filed::parse(&text);
        if parsed.is_none() && unparsable == Unparsable::Remove {
            if let Err(error) = std::fs::remove_file(path) {
                if error.kind() != std::io::ErrorKind::NotFound {
                    self.announce(&format!("could not remove {}: {error}", path.display()));
                }
            }
        }
        parsed
    }

    /// Whether a read may touch the cache: not on a dry run.
    fn cache_writes(&self) -> CacheWrites {
        if self.dry_run {
            CacheWrites::ReadOnly
        } else {
            CacheWrites::Write
        }
    }

    fn guard_dir(&self) -> PathBuf {
        self.state_dir.join("orchestrator").join("main-ci")
    }

    /// Says `line` on stderr and in `pass.log`; a dry run writes no log line.
    fn announce(&self, line: &str) {
        eprintln!("greenlift: {}: {line}", self.slug);
        if !self.dry_run {
            if let Err(error) = pass_log(&self.own_dir, line) {
                eprintln!(
                    "greenlift: {}: could not write pass.log: {error}",
                    self.slug
                );
            }
        }
    }

    /// What marker file `name` of the programme holds for `repo`.
    fn marker_of(&self, name: &str, repo: &str) -> Option<String> {
        read_lines(&self.own_dir.join(name))
            .into_iter()
            .find_map(|line| {
                let (head, rest) = line.split_once(' ')?;
                (head == repo).then(|| rest.to_string())
            })
    }

    /// Sets what marker `name` holds for `repo`, `None` dropping it; a dry
    /// run writes nothing. The file is removed when no line is left.
    fn set_marker(&self, name: &str, repo: &str, state: Option<&str>) {
        if self.dry_run {
            return;
        }
        let path = self.own_dir.join(name);
        let mut lines: Vec<String> = read_lines(&path)
            .into_iter()
            .filter(|line| line.split_once(' ').is_none_or(|(head, _)| head != repo))
            .collect();
        if let Some(state) = state {
            lines.push(format!("{repo} {state}"));
        }
        lines.sort();
        let written = if lines.is_empty() {
            match std::fs::remove_file(&path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            }
        } else {
            std::fs::create_dir_all(&self.own_dir).and_then(|()| {
                greenlift_core::fsutil::write_atomic(&path, &format!("{}\n", lines.join("\n")))
            })
        };
        if let Err(error) = written {
            eprintln!(
                "greenlift: {}: could not write {}: {error}",
                self.slug,
                path.display()
            );
        }
    }

    /// Says `line` once per change of `state` under marker `name` for `repo`.
    fn say_once(&self, name: &str, repo: &str, state: Option<&str>, line: Option<&str>) {
        if self.marker_of(name, repo).as_deref() == state {
            return;
        }
        if let Some(line) = line {
            self.announce(line);
        }
        self.set_marker(name, repo, state);
    }

    /// Appends one line to `events.jsonl`; true when it is on disk, or a dry
    /// run, which writes none.
    fn append_guard_event(&self, kind: &str, repo: &str, more: Value) -> bool {
        if self.dry_run {
            return true;
        }
        let mut line = json!({
            "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
            "kind": kind,
            "repo": repo,
            "programme": self.slug,
        });
        if let (Some(object), Some(extra)) = (line.as_object_mut(), more.as_object()) {
            object.extend(extra.clone());
        }
        match greenlift_programme::programme::orchestrator::append_json(&self.state_dir, &line) {
            Ok(()) => true,
            Err(error) => {
                eprintln!("greenlift: {}: could not append {kind}: {error}", self.slug);
                false
            }
        }
    }

    /// The guard step: reads main's CI for every repository a ready ticket
    /// touches, holds back what touches a red one, moves repair tickets to
    /// the front, and files one repair per red.
    pub(in crate::cli::programme::drive) fn guard_main_red(&mut self) {
        let Some(guard) = self.main_red.clone() else {
            return;
        };
        let setting = guard_setting(guard.env, guard.machine);
        match &setting.warning {
            Some(warning) => self.say_once("main_red_env", "env", Some(warning), Some(warning)),
            None => self.set_marker("main_red_env", "env", None),
        }
        if !setting.on {
            let source = match setting.source {
                GuardSource::Env => "env",
                GuardSource::MachineToml => "machine.toml",
                GuardSource::Default => "default",
            };
            let line = format!("main-red guard off ({source})");
            self.say_once("main_red_off", "guard", Some(source), Some(&line));
            return;
        }
        self.set_marker("main_red_off", "guard", None);
        self.report.main_red.ready_before = self.ready.len();

        let mut repos: Vec<String> = Vec::new();
        for id in &self.ready {
            for repo in guard.tickets.get(id).map_or(&[][..], |t| &t.repos[..]) {
                if !repos.contains(repo) {
                    repos.push(repo.clone());
                }
            }
        }
        let dirs: Vec<PathBuf> = repos.iter().map(|repo| guard.root.join(repo)).collect();
        guard.ci.read_ahead(self.gate, &dirs, self.cache_writes());
        let mut red: BTreeSet<String> = BTreeSet::new();
        for repo in &repos {
            let dir = guard.root.join(repo);
            let verdict = guard.ci.verdict(self.gate, &dir, self.cache_writes());
            // A signal also ends `gh`, so what was read says nothing: write
            // nothing for it.
            if (self.interrupted)() {
                break;
            }
            guard
                .reads
                .borrow_mut()
                .insert(repo.clone(), verdict.clone());
            match verdict {
                Verdict::Red { since, jobs } => {
                    let line = self.on_red(&guard, repo, &dir, &since, &jobs);
                    self.report.main_red.red.push(line);
                    red.insert(repo.clone());
                }
                Verdict::Green => self.on_clear(&guard, repo, &dir, &[]),
                Verdict::Suspect { jobs } => {
                    let said: Vec<String> = jobs
                        .iter()
                        .map(|job| format!("{} failed once on {}", job.name, short_sha(&job.sha)))
                        .collect();
                    self.on_clear(&guard, repo, &dir, &said);
                }
                // Unknown never touches the red markers: an outage re-files nothing.
                Verdict::Unknown(reason) => {
                    let line = format!("main CI unread for {repo}: {reason}");
                    self.say_once("main_ci_unread", repo, Some(&reason), Some(&line));
                }
            }
        }
        self.gate.note_cut_at(CHECK_STEP);
        if red.is_empty() {
            return;
        }

        let mut front = Vec::new();
        let mut rest = Vec::new();
        for id in std::mem::take(&mut self.ready) {
            let ticket = guard.tickets.get(&id);
            if ticket.is_some_and(|t| t.repairs_main) {
                front.push(id);
            } else if ticket.is_some_and(|t| t.repos.iter().any(|r| red.contains(r))) {
                self.report.main_red.held_back.push(id);
            } else {
                rest.push(id);
            }
        }
        front.extend(rest);
        self.ready = front;
    }

    /// Main's verdict for `repo` as this pass read it, read now when no
    /// ticket of the ready set touched it. `None` when the guard is off.
    fn repo_verdict(&self, guard: &Guard<'_>, repo: &str) -> Option<Verdict> {
        if !guard_setting(guard.env, guard.machine).on {
            return None;
        }
        if let Some(read) = guard.reads.borrow().get(repo) {
            return Some(read.clone());
        }
        let verdict = guard
            .ci
            .verdict(self.gate, &guard.root.join(repo), self.cache_writes());
        self.gate.note_cut_at(CHECK_STEP);
        guard
            .reads
            .borrow_mut()
            .insert(repo.to_string(), verdict.clone());
        Some(verdict)
    }

    /// The verdicts of every repository `ticket` touches; `None` when the
    /// guard is off or the ticket is unknown to it.
    fn ticket_verdicts(&self, ticket: &str) -> Option<Vec<(String, Verdict)>> {
        let guard = self.main_red.as_ref()?;
        let repos = &guard.tickets.get(ticket)?.repos;
        repos
            .iter()
            .map(|repo| Some((repo.clone(), self.repo_verdict(guard, repo)?)))
            .collect()
    }

    /// How the repositories of `ticket` read for a `HELD wait: main red`.
    pub(in crate::cli::programme::drive) fn main_red_state(
        &self,
        ticket: Option<&str>,
    ) -> RedState {
        let Some(verdicts) = ticket.and_then(|id| self.ticket_verdicts(id)) else {
            return RedState::Unread;
        };
        if verdicts.is_empty() {
            return RedState::Unread;
        }
        if verdicts
            .iter()
            .any(|(_, verdict)| matches!(verdict, Verdict::Red { .. }))
        {
            RedState::Red
        } else if verdicts
            .iter()
            .any(|(_, verdict)| matches!(verdict, Verdict::Unknown(_)))
        {
            RedState::Unread
        } else {
            RedState::Clear
        }
    }

    /// The note a held or ended event's brief carries while a repository of
    /// its ticket reads red; `None` when none does. The mode is the
    /// strictest of the ticket's repositories: any mode but rnd wins.
    pub(in crate::cli::programme::drive) fn main_red_note(
        &self,
        ticket: Option<&str>,
    ) -> Option<MainRedNote> {
        let id = ticket?;
        let guard = self.main_red.as_ref()?;
        let verdicts = self.ticket_verdicts(id)?;
        let reds: Vec<RedMain> = verdicts
            .iter()
            .filter_map(|(_, verdict)| match verdict {
                Verdict::Red { since, jobs } => {
                    let mut jobs = jobs.clone();
                    jobs.sort();
                    Some(RedMain {
                        since9: short_sha(since),
                        jobs,
                    })
                }
                Verdict::Green | Verdict::Suspect { .. } | Verdict::Unknown(_) => None,
            })
            .collect();
        if reds.is_empty() {
            return None;
        }
        let rnd = verdicts.iter().all(|(repo, _)| {
            let mode = origin_project_mode(self.gate, &guard.root.join(repo));
            self.gate.note_cut_at("a repository's mode");
            mode == ProjectMode::Rnd
        });
        Some(MainRedNote { reds, rnd })
    }

    /// A repository that reads red: the once-per-change report, the stuck
    /// line, and the repair. Returns the repository's summary entry.
    fn on_red(
        &mut self,
        guard: &Guard<'_>,
        repo: &str,
        dir: &Path,
        since: &str,
        jobs: &[String],
    ) -> RedRepo {
        let since9 = short_sha(since);
        let mut jobs = jobs.to_vec();
        jobs.sort();
        self.set_marker("main_ci_unread", repo, None);
        let state = format!("{since9} {}", jobs.join(", "));
        if self.marker_of("main_red", repo).as_deref() != Some(state.as_str()) {
            self.announce(&format!(
                "{repo}: main red since {since9}: {}",
                jobs.join(", ")
            ));
            let event = json!({"since": since9, "jobs": jobs});
            if self.append_guard_event("main_red", repo, event) {
                self.set_marker("main_red", repo, Some(&state));
            }
        }
        self.note_stuck(repo, &since9);
        let repair = self.file_repair(guard, repo, dir, &since9, &jobs);
        RedRepo {
            since: since9,
            jobs,
            repair,
        }
    }

    /// One `main_red_stuck` line when a red outlasts [`STUCK_SECS`]. The time
    /// the red was first seen is kept in the `main_red_at` marker.
    fn note_stuck(&self, repo: &str, since9: &str) {
        if self.dry_run {
            return;
        }
        let first_seen = self.marker_of("main_red_at", repo).and_then(|text| {
            let (seen_since, at) = text.split_once(' ')?;
            if seen_since == since9 {
                at.parse::<i64>().ok()
            } else {
                None
            }
        });
        let Some(at) = first_seen else {
            self.set_marker("main_red_at", repo, Some(&format!("{since9} {}", self.now)));
            return;
        };
        if self.now - at < STUCK_SECS
            || self.marker_of("main_red_stuck", repo).as_deref() == Some(since9)
        {
            return;
        }
        self.announce(&format!(
            "{repo}: main red since {since9} for over 6 h; the guard keeps holding"
        ));
        if self.append_guard_event("main_red_stuck", repo, json!({"since": since9})) {
            self.set_marker("main_red_stuck", repo, Some(since9));
        }
    }

    /// A repository that reads green or suspect: a standing red ends, and the
    /// repair marker with it.
    fn on_clear(&self, guard: &Guard<'_>, repo: &str, dir: &Path, suspects: &[String]) {
        if self.marker_of("main_red", repo).is_some() {
            self.announce(&format!("{repo}: main green"));
            if self.append_guard_event("main_green", repo, json!({})) {
                for name in ["main_red", "main_red_at", "main_red_stuck"] {
                    self.set_marker(name, repo, None);
                }
            }
        }
        if !self.dry_run {
            match self.filed_path(guard, dir) {
                Ok(filed) => match std::fs::remove_file(&filed) {
                    Err(error) if error.kind() != std::io::ErrorKind::NotFound => eprintln!(
                        "greenlift: {}: could not remove {}: {error}",
                        self.slug,
                        filed.display()
                    ),
                    _ => {}
                },
                // The marker stays; a later green pass removes it.
                Err(error) => {
                    if !(self.interrupted)() {
                        self.announce(&format!(
                            "{repo}: could not clear the old repair record ({error}); \
                             the next pass tries again"
                        ));
                    }
                }
            }
        }
        self.set_marker("main_ci_unread", repo, None);
        let suspect = (!suspects.is_empty()).then(|| suspects.join("; "));
        let line = suspect
            .as_ref()
            .map(|text| format!("{repo}: main suspect: {text}"));
        self.say_once("main_suspect", repo, suspect.as_deref(), line.as_deref());
    }

    /// The repository's shared `.filed` marker.
    fn filed_path(&self, guard: &Guard<'_>, dir: &Path) -> Result<PathBuf, ProgrammeError> {
        let key = guard.ci.repo_key(self.gate, dir)?;
        Ok(self.guard_dir().join(format!("{key}.filed")))
    }

    /// git or `gh` did not say whether a repair exists, so none is filed and
    /// the next pass asks again. Returns the summary's repair word.
    fn repair_unanswered(&self, repo: &str, error: &RepairLookUpError) -> String {
        let (word, check) = match error {
            RepairLookUpError::Git(_) => ("not filed (git gave no answer)", String::new()),
            RepairLookUpError::Gh { owner, name, .. } => (
                "not filed (open PRs not listed)",
                format!(
                    "; check: gh pr list --repo {owner}/{name} --state open --limit 1000 \
                     --json number,title,body,files"
                ),
            ),
        };
        if !(self.interrupted)() {
            self.announce(&format!(
                "{repo}: repair not filed ({error}); the next pass looks again{check}"
            ));
        }
        word.to_string()
    }

    /// How many repair runs for this red ended without a `DONE`.
    fn ended_repairs(&self, repo: &str, since9: &str) -> usize {
        let runs_dir = self.own_dir.join("runs");
        let prefix = main_red_prefix(repo, since9);
        self.events
            .events
            .iter()
            .filter(|(key, entry)| {
                key.starts_with(&prefix)
                    && entry.kind == EventKind::MainRed
                    && matches!(outcome_of(entry, &runs_dir), Outcome::Ended)
            })
            .count()
    }

    /// The marker as it stands for this red: a marker of another since, or a
    /// queued one whose event ended without `DONE`, is dropped; one whose
    /// event answered `DONE` becomes `filed` or `reused`. A dry run changes
    /// nothing.
    fn current_marker(&self, path: &Path, since9: &str) -> Option<Filed> {
        let unparsable = if self.dry_run {
            Unparsable::Keep
        } else {
            Unparsable::Remove
        };
        let found = self.read_filed(path, unparsable)?;
        let drop_it = |this: &Self| {
            if !this.dry_run {
                if let Err(error) = std::fs::remove_file(path) {
                    eprintln!(
                        "greenlift: {}: could not remove {}: {error}",
                        this.slug,
                        path.display()
                    );
                }
            }
        };
        if found.since != since9 {
            drop_it(self);
            return None;
        }
        if found.state != "queued" {
            return Some(found);
        }
        let runs_dir = self.own_dir.join("runs");
        match self
            .events
            .events
            .get(&found.reference)
            .map(|entry| outcome_of(entry, &runs_dir))
        {
            Some(Outcome::Ended) => {
                drop_it(self);
                None
            }
            Some(Outcome::Done(answer)) => {
                let settled = Filed {
                    state: if answer.reused { "reused" } else { "filed" },
                    since: since9.to_string(),
                    reference: answer.reference,
                };
                if !self.dry_run {
                    if let Err(error) = greenlift_core::fsutil::write_atomic(path, &settled.line())
                    {
                        eprintln!(
                            "greenlift: {}: could not write {}: {error}",
                            self.slug,
                            path.display()
                        );
                    }
                }
                Some(settled)
            }
            Some(Outcome::Running) => Some(found),
            None if self.marker_is_stale(path) => {
                if !self.dry_run {
                    self.announce(&format!(
                        "dropped {}: its queued repair event is not in the store",
                        path.display()
                    ));
                }
                drop_it(self);
                None
            }
            None => Some(found),
        }
    }

    /// Whether the marker file was written more than [`STALE_QUEUED_SECS`]
    /// before this pass: a queued event that never reached the store by then
    /// is lost, and its marker would hold the red unclaimed for good.
    fn marker_is_stale(&self, path: &Path) -> bool {
        std::fs::metadata(path)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|modified| modified.duration_since(SystemTime::UNIX_EPOCH).ok())
            .is_some_and(|written| {
                i64::try_from(written.as_secs()).is_ok_and(|at| self.now - at > STALE_QUEUED_SECS)
            })
    }

    /// One repair per red: reuse what exists, else claim the repo marker and
    /// queue one `main_red` event. Returns the summary's repair word.
    fn file_repair(
        &mut self,
        guard: &Guard<'_>,
        repo: &str,
        dir: &Path,
        since9: &str,
        jobs: &[String],
    ) -> String {
        let path = match self.filed_path(guard, dir) {
            Ok(path) => path,
            Err(error) => return self.repair_unanswered(repo, &RepairLookUpError::Git(error)),
        };
        if let Some(found) = self.current_marker(&path, since9) {
            return found.said();
        }
        let looked_up = guard.ci.existing_repair(self.gate, dir, since9, jobs);
        // A signal ends git and `gh pr list` too, so what they said is moot.
        if (self.interrupted)() {
            return "not filed (interrupted)".to_string();
        }
        let existing = match looked_up {
            Ok(existing) => existing,
            Err(error) => return self.repair_unanswered(repo, &error),
        };
        if self.dry_run {
            return existing.unwrap_or_else(|| {
                self.report
                    .say(format!("would file repair ticket for {repo}"));
                "would be queued".to_string()
            });
        }
        let key = main_red_key(repo, since9, self.ended_repairs(repo, since9));
        let (claim, queue) = match &existing {
            Some(reference) => (
                Filed {
                    state: "reused",
                    since: since9.to_string(),
                    reference: reference.clone(),
                },
                false,
            ),
            None => (
                Filed {
                    state: "queued",
                    since: since9.to_string(),
                    reference: key.clone(),
                },
                true,
            ),
        };
        match claim_exclusively(&path, &claim.line()) {
            Ok(true) => {
                if queue {
                    self.pending.push(Event {
                        key,
                        kind: EventKind::MainRed,
                        ticket: None,
                        detail: main_red_detail(repo, dir, since9, jobs),
                    });
                }
                claim.said()
            }
            Ok(false) => self
                .read_filed(&path, Unparsable::Keep)
                .map_or_else(|| claim.said(), |won| won.said()),
            Err(error) => {
                self.announce(&format!("could not write {}: {error}", path.display()));
                self.append_guard_event(
                    "main_red_repair_failed",
                    repo,
                    json!({"since": since9, "error": error.to_string()}),
                );
                format!("not filed ({error})")
            }
        }
    }
}
