//! The notifier: one pass of `programme notify`.

use super::state::{gather_digest, read_state, write_state};
use super::{
    clear_stale_bodies, say, Caller, Clock, DigestOutcome, DigestRun, Files, MakePoster,
    NotifyArgs, Posted, Poster, Ran, Stopped, Webhook,
};
use chrono::NaiveDate;
use greenlift_core::procs::interrupt;
use greenlift_core::procs::LockFile;
use greenlift_programme::programme::notify::{self as rules, DaySpend, State};
use greenlift_programme::programme::orchestrator;
use std::io::Write;

/// A run under way: it owns the state it reads and writes.
pub(super) struct Notifier<'a> {
    files: &'a Files,
    webhook: &'a Webhook,
    args: &'a NotifyArgs<'a>,
    clock: Clock,
    bytes: Vec<u8>,
    first_run: bool,
    state: State,
    poster: Option<Box<dyn Poster>>,
    ran: Ran,
    /// Held until [`Notifier::close`]; none under `--dry-run`.
    lock: Option<LockFile>,
}

impl<'a> Notifier<'a> {
    /// Takes the lock, reads the state and the events, and builds the
    /// poster. `Err` is a run that ends here.
    pub(super) fn open(
        files: &'a Files,
        webhook: &'a Webhook,
        make_poster: &MakePoster<'_>,
        clock: Clock,
        args: &'a NotifyArgs<'a>,
    ) -> Result<Self, Ran> {
        let lock = Self::lock(files, args)?;
        let fail = |line: String| {
            crate::cli::ctx::say(line);
            Ran {
                failed: true,
                ..Ran::default()
            }
        };
        let stored = read_state(&files.state).map_err(|error| {
            fail(format!(
                "notify: {}: {error}; fix or delete it",
                files.state.display()
            ))
        })?;
        let bytes = match std::fs::read(&files.events) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            // Unreadable is not empty: an empty read would rewind the cursor.
            Err(error) => return Err(fail(format!("notify: {}: {error}", files.events.display()))),
        };
        let first_run = stored.is_none();
        let state = stored.unwrap_or_else(|| State {
            offset: rules::end_of_complete(&bytes),
            digest_day: Some(rules::yesterday(clock.now).format("%Y-%m-%d").to_string()),
            ..State::default()
        });
        let mut notifier = Self {
            files,
            webhook,
            args,
            clock,
            bytes,
            first_run,
            state,
            poster: None,
            ran: Ran::default(),
            lock,
        };
        notifier.snapshot_spend();
        notifier.state.prune(clock.now);
        notifier.poster = notifier.poster_for(make_poster);
        Ok(notifier)
    }

    /// The run's lock, and stale body files cleared under it. `--dry-run`
    /// takes none and writes nothing.
    fn lock(files: &Files, args: &NotifyArgs<'_>) -> Result<Option<LockFile>, Ran> {
        if args.dry_run {
            return Ok(None);
        }
        let failed = |line: String| {
            crate::cli::ctx::say(line);
            Ran {
                failed: true,
                ..Ran::default()
            }
        };
        orchestrator::ensure_dir(&files.state_dir)
            .map_err(|error| failed(format!("notify: the state directory: {error}")))?;
        match LockFile::try_acquire_private(&files.lock) {
            Ok(Some(lock)) => {
                clear_stale_bodies(&files.bodies);
                Ok(Some(lock))
            }
            Ok(None) => {
                say(args, "notify: busy (another notify runs); skipped");
                Err(Ran {
                    busy: true,
                    ..Ran::default()
                })
            }
            Err(error) => Err(failed(format!(
                "notify: the lock {}: {error}",
                files.lock.display()
            ))),
        }
    }

    /// Whether anything can go out (or be printed under `--dry-run`).
    fn active(&self) -> bool {
        self.poster.is_some() || self.args.dry_run
    }

    /// Keeps the day's measured spend: `spend.json` holds only the day being
    /// measured, and the digest of a finished day still needs its figure.
    fn snapshot_spend(&mut self) {
        if let Some(spend) = orchestrator::read_spend(&self.files.state_dir) {
            self.state.spend_by_day.insert(
                spend.day.clone(),
                DaySpend {
                    spend_micros: spend.spend_micros,
                    complete: spend.complete,
                },
            );
        }
    }

    /// The poster for a usable webhook; for an absent or refused file, says
    /// so (an absent one under `tick` once a UTC day) and returns `None`.
    fn poster_for(&mut self, make_poster: &MakePoster<'_>) -> Option<Box<dyn Poster>> {
        match self.webhook {
            Webhook::Ready(url) => Some(make_poster(url.clone())),
            Webhook::Absent(path) => {
                let today = self.clock.now.format("%Y-%m-%d").to_string();
                let said = self.state.absent_said.as_deref() == Some(today.as_str());
                if self.args.caller == Caller::Command || !said {
                    crate::cli::ctx::say(format_args!(
                        "notify: no webhook file at {}; pages and the digest are off until it exists (see the sessions webhook steps in docs/plans/2026-12-08-session-notifier.md)",
                        path.display()
                    ));
                    self.state.absent_said = Some(today);
                }
                self.ran.digest = DigestOutcome::Off;
                None
            }
            Webhook::Refused(line) => {
                crate::cli::ctx::say(line);
                self.ran.refused_file = true;
                self.ran.digest = DigestOutcome::Off;
                None
            }
        }
    }

    /// Pages the new lines, at most [`rules::PAGES_PER_RUN`] posts. The
    /// cursor moves past a line once it is paged, refused, seen before or
    /// not a page; a transient failure, a gone webhook, a signal or the cap
    /// keeps it before the line.
    pub(super) fn page(&mut self) {
        if !self.active() || self.first_run {
            return;
        }
        let from = rules::start_offset(&self.state, &self.bytes);
        let mut cursor = from;
        let mut posts = 0;
        for line in rules::scan(&self.bytes, from) {
            let Some(event) = &line.value else {
                crate::cli::ctx::say(format_args!(
                    "notify: events.jsonl: a line that is not a JSON object, skipped"
                ));
                cursor = line.end;
                continue;
            };
            let page = rules::page_of(event, self.clock.now);
            let Some(page) = page.filter(|page| !self.state.seen(&page.identity)) else {
                cursor = line.end;
                continue;
            };
            if posts >= rules::PAGES_PER_RUN || self.signalled() {
                break;
            }
            posts += 1;
            match self.post(&page.text) {
                None => {
                    self.ran.paged += 1;
                    cursor = line.end;
                }
                Some(Posted::Ok) => {
                    self.ran.paged += 1;
                    self.state.paged.insert(page.identity, page.at);
                    self.state.last_ok_at = Some(orchestrator::now_rfc3339());
                    cursor = line.end;
                }
                Some(Posted::Refused(why)) => {
                    self.failure(&page.identity, why);
                    self.state.failed.insert(page.identity, page.at);
                    cursor = line.end;
                }
                Some(Posted::Transient(why) | Posted::Gone(why)) => {
                    self.failure(&page.identity, why);
                    self.ran.stopped = Some(Stopped::Failure);
                    break;
                }
            }
        }
        if !self.args.dry_run {
            self.state.offset = cursor;
        }
    }

    /// Posts the due digest, unless the run already stopped.
    pub(super) fn digest(&mut self, forced: Option<NaiveDate>) {
        if !self.active() {
            return;
        }
        let run = if forced.is_some() {
            DigestRun::Forced
        } else {
            DigestRun::Due
        };
        let due = forced
            .or_else(|| rules::digest_due(&self.state, self.clock.now, self.clock.local_hour));
        let Some(day) = due else {
            return;
        };
        if self.ran.stopped.is_some() || self.signalled() {
            self.ran.digest = DigestOutcome::Skipped;
            return;
        }
        let input = gather_digest(&self.files.state_dir, &self.bytes, day, &self.state);
        let posted = self.post(&rules::digest_text(&input));
        let day_text = day.format("%Y-%m-%d").to_string();
        let moves_day = run == DigestRun::Due;
        self.ran.digest = match posted {
            None => DigestOutcome::Printed,
            Some(Posted::Ok) => {
                self.state.last_ok_at = Some(orchestrator::now_rfc3339());
                if moves_day {
                    self.state.digest_day = Some(day_text);
                }
                DigestOutcome::Posted
            }
            Some(Posted::Refused(why)) => {
                // Not retried: a refused body would be refused every tick.
                self.failure(&format!("the digest of {day}"), why);
                if moves_day {
                    self.state.digest_day = Some(day_text);
                }
                DigestOutcome::Refused
            }
            Some(Posted::Transient(why) | Posted::Gone(why)) => {
                self.failure(&format!("the digest of {day}"), why);
                DigestOutcome::Failed
            }
        };
    }

    /// Says a failed post and records it.
    fn failure(&mut self, what: &str, why: String) {
        crate::cli::ctx::say(format_args!("notify: post failed for {what}: {why}"));
        self.state.last_error = Some(why);
        self.ran.failed = true;
    }

    /// A signal since `defer`: the run stops before its next post.
    fn signalled(&mut self) -> bool {
        match interrupt::pending() {
            Some(signal) => {
                crate::cli::ctx::say(format_args!(
                    "notify: stopped on a signal; the rest waits for the next run"
                ));
                self.ran.stopped = Some(Stopped::Signal(signal));
                true
            }
            None => false,
        }
    }

    /// Posts `text`, or prints its body under `--dry-run` (`None`).
    fn post(&self, text: &str) -> Option<Posted> {
        let body = rules::body(text);
        if self.args.dry_run {
            let mut stdout = std::io::stdout().lock();
            if let Err(error) = writeln!(stdout, "{body}") {
                // A closed pipe (`| head -1`) ends the output, quietly.
                if error.kind() != std::io::ErrorKind::BrokenPipe {
                    crate::cli::ctx::say(format_args!("notify: stdout: {error}"));
                }
            }
            return None;
        }
        Some(self.poster.as_ref().map_or_else(
            || Posted::Transient("no webhook".into()),
            |poster| poster.post(&body),
        ))
    }

    /// Writes the state (not under `--dry-run`), releases the lock and
    /// prints the summary line.
    pub(super) fn close(mut self) -> Ran {
        if self.ran.stopped.is_none() {
            if let Some(signal) = interrupt::pending() {
                self.ran.stopped = Some(Stopped::Signal(signal));
            }
        }
        self.state.head = self
            .bytes
            .iter()
            .position(|byte| *byte == b'\n')
            .map(|at| rules::head_hash(&self.bytes[..at]));
        if !self.args.dry_run {
            if let Err(error) = write_state(&self.files.state, &self.state) {
                crate::cli::ctx::say(format_args!(
                    "notify: could not write {}: {error}",
                    self.files.state.display()
                ));
                self.ran.failed = true;
            }
        }
        drop(self.lock.take());
        let line = match self.webhook {
            Webhook::Absent(_) => "notify: off (no webhook file)".to_string(),
            Webhook::Refused(_) | Webhook::Ready(_) => format!(
                "notify: {} paged, digest {}",
                self.ran.paged,
                self.ran.digest.word()
            ),
        };
        if !self.args.quiet || self.ran.failed || self.ran.refused_file {
            crate::cli::ctx::say(line);
        }
        self.ran
    }
}
