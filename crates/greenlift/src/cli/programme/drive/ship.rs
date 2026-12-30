//! The pull requests cluster actors handed to the drive (`HELD fork-pr`,
//! t58): at most one a pass is read from the forge and shipped, and each ends
//! as the `done` or `held` event of its launch.

use super::super::shell_quote;
use super::eligible::pass_log;
use super::pass;
use super::Pass;
use greenlift_programme::programme::drive::{
    self, Decision, Event, EventKind, LaunchRow, ShipExit, ShipMemo, ShipOutcome,
};
use greenlift_programme::programme::reap::{self, Runner};
use greenlift_programme::programme::stranded::forge::{Forge, ForgeError};
use std::time::Duration;

/// `greengate ship --wait 0` ends by itself well before: a Forgejo merge takes
/// up to 305 s and its read-back 30 more.
const SHIP_WALL: Duration = Duration::from_secs(10 * 60);

/// What one ask of a pull request gave.
enum Asked {
    Merged,
    Refused {
        why: String,
        next: NextStep,
    },
    /// Pending, blocked or unread: asked again.
    Wait {
        why: String,
        next: NextStep,
    },
    /// A signal is pending: nothing is settled and the next pass asks again.
    Interrupted,
}

/// What a person is told to run for a pull request that did not merge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NextStep {
    /// It was read and is the actor's own: `greengate ship`.
    Ship,
    /// It is not the actor's, or could not be read: nothing merges it.
    Nothing,
}

/// One ask's answer, with the URL the forge gave the pull request; `None`
/// before the forge was read.
struct Answer {
    asked: Asked,
    url: Option<String>,
}

/// One row whose pull request is still to be shipped.
struct Waits {
    row: LaunchRow,
    number: u64,
}

/// `event` with what its run must know of a session that ran in an actor.
pub(super) fn from_an_actor(mut event: Event, slug: &str) -> Event {
    if event.kind == EventKind::Done {
        return event;
    }
    let ticket = event.ticket.as_deref().unwrap_or_default();
    // The detail stays last: it may end in a command to copy.
    event.detail = format!(
        "the session ran in a cluster actor (a ticket held for a tool the actor lacks gets \
         `place = \"mac\"` in docs/programmes/{slug}/{ticket}.md); {}",
        event.detail
    );
    event
}

fn clock(unix: i64) -> String {
    chrono::DateTime::from_timestamp(unix, 0)
        .map_or_else(|| "??:??".to_string(), |at| at.format("%H:%M").to_string())
}

impl Pass<'_> {
    /// Makes the event of an ended or held launch, or says why none is left
    /// to run.
    pub(super) fn offer(&mut self, ticket: &str, event: Event) {
        if event.kind == EventKind::Done {
            self.done.insert(event.key.clone());
        }
        // An event whose run was started needs nothing more, and must not
        // keep the map from reading as drained.
        if self.decide(&event.key) == Decision::Skip {
            self.say_given_up(&event.key);
        } else {
            self.evented.insert(ticket.to_string());
            self.pending.push(event);
        }
    }

    /// The `HELD fork-pr` rows of a pass: a remembered outcome makes its
    /// event again, and of the waiting ones the one asked longest ago, a
    /// never-asked one first, is asked. Their tickets start nowhere.
    pub(super) fn ship_fork_prs(&mut self, rows: Vec<LaunchRow>) {
        let mut waiting = Vec::new();
        for row in rows {
            self.evented.insert(row.ticket.clone());
            let memo = self.events.cluster.ships.get(&row.session);
            if let Some(outcome) = memo.and_then(|memo| memo.outcome.clone()) {
                self.shipped_event(&row, outcome);
                continue;
            }
            let text = row.report.as_ref().map_or("", |report| &report.text);
            match drive::reported_pr(text) {
                Some(number) => waiting.push(Waits { number, row }),
                None => {
                    let why = format!("no pull request URL in its report: {text}");
                    self.settle_ship(&row, ShipOutcome::Refused(why));
                }
            }
        }
        // One waiting keeps the map from reading as drained, asked or not.
        self.cluster.waiting = !waiting.is_empty();
        waiting.sort_by_key(|one| {
            let memo = self.events.cluster.ships.get(&one.row.session);
            memo.map(|memo| memo.last_asked)
        });
        let mut waiting = waiting.into_iter();
        if let Some(first) = waiting.next() {
            self.ask_to_ship(&first);
        }
        for other in waiting {
            let memo = self.events.cluster.ships.get(&other.row.session);
            let since = memo.map(|memo| memo.first_asked);
            self.say_waiting(
                &other.row.ticket,
                &self.pr_name(other.number),
                "queued: one pull request is shipped per pass",
                since,
            );
        }
    }

    /// A pull request the forge gave no URL of yet.
    fn pr_name(&self, number: u64) -> String {
        format!("{} pull request {number}", self.repo)
    }

    fn say_waiting(&mut self, id: &str, pr: &str, why: &str, since: Option<i64>) {
        let since = since.map_or_else(String::new, |at| format!(", asked since {} UTC", clock(at)));
        self.report
            .say(format!("waiting {id}: {pr} ({why}){since}"));
    }

    fn ask_to_ship(&mut self, one: &Waits) {
        let id = one.row.ticket.clone();
        if self.dry_run {
            let line = format!("would ship {id}: {}", self.pr_name(one.number));
            self.report.say(line);
            return;
        }
        if (self.interrupted)() {
            return;
        }
        let first_asked = self.note_asked(&one.row.session);
        let Answer { asked, url } = self.try_ship(&id, one.number);
        let pr = url.unwrap_or_else(|| self.pr_name(one.number));
        let (why, next) = match asked {
            Asked::Merged => return self.settle_ship(&one.row, ShipOutcome::Merged(pr)),
            Asked::Refused { why, next } => (why, next),
            Asked::Wait { why, next } if drive::ship_overdue(first_asked, self.now) => {
                (format!("not shipped after 2 h: {why}"), next)
            }
            Asked::Wait { why, .. } => return self.say_waiting(&id, &pr, &why, Some(first_asked)),
            Asked::Interrupted => {
                let line = format!("ship of {id} deferred to the next pass: interrupted");
                return self.report.say(line);
            }
        };
        let next = match next {
            NextStep::Ship => format!(
                "; run: cd {} && greengate ship {}",
                shell_quote(&self.disk.repo_dir.to_string_lossy()),
                one.number
            ),
            NextStep::Nothing => String::new(),
        };
        self.settle_ship(&one.row, ShipOutcome::Refused(format!("{why}: {pr}{next}")));
    }

    /// Records this ask of `session`'s pull request; when it was first asked.
    fn note_asked(&mut self, session: &str) -> i64 {
        let now = self.now;
        let ships = &mut self.events.cluster.ships;
        let memo = ships.entry(session.to_string()).or_insert(ShipMemo {
            first_asked: now,
            last_asked: now,
            outcome: None,
        });
        memo.last_asked = now;
        let first_asked = memo.first_asked;
        self.write_store();
        first_asked
    }

    /// Reads pull request `number` of the map's repository and ships it when
    /// it is the actor's own.
    fn try_ship(&self, id: &str, number: u64) -> Answer {
        let unread = |why: String| Answer {
            asked: Asked::Wait {
                why,
                next: NextStep::Nothing,
            },
            url: None,
        };
        let repo_dir = &self.disk.repo_dir;
        let Some(entry) = self.cluster.launchers.get(&self.repo) else {
            return unread(format!(
                "no [drive.cluster.{}] in machine.toml to name the actor's fork",
                self.repo
            ));
        };
        let home = match greenlift_core::paths::home_dir() {
            Ok(home) => home,
            Err(error) => return unread(format!("~/.netrc: {error}")),
        };
        let netrc = home.join(".netrc");
        let read =
            Forge::open(&reap::Real, repo_dir, &netrc).and_then(|forge| forge.pull_request(number));
        let refused = |why: String| Asked::Refused {
            why,
            next: NextStep::Nothing,
        };
        // A signal cut the reads, or came while they ran: whatever they
        // answered, nothing is settled and no merge starts.
        if (self.interrupted)() {
            return Answer {
                asked: Asked::Interrupted,
                url: None,
            };
        }
        let pr = match read {
            Ok(Some(pr)) => pr,
            Ok(None) => {
                return Answer {
                    asked: refused("the forge has no such pull request".to_string()),
                    url: None,
                }
            }
            Err(ForgeError::Interrupted) => {
                return Answer {
                    asked: Asked::Interrupted,
                    url: None,
                }
            }
            Err(error) => return unread(format!("unread: {error}")),
        };
        let branch = format!("prog/{}/{id}", self.slug);
        let asked = match drive::judge_fork_pr(&pr, &entry.fork, &branch) {
            Ok(()) => self.run_ship(number, &pr.url),
            Err(why) => refused(why.to_string()),
        };
        Answer {
            asked,
            url: Some(pr.url),
        }
    }

    /// `greengate ship` in the main checkout. A signal waits for it: a merge
    /// cut half way has no known outcome.
    fn run_ship(&self, number: u64, url: &str) -> Asked {
        pass::tell_map(
            self.slug,
            &format!("shipping {url}; a merge can take 6 min, and Ctrl-C waits for it"),
        );
        let number = number.to_string();
        let args = ["ship", &number, "--wait", "0", "--json"];
        let next = NextStep::Ship;
        let out = match reap::Real.run("greengate", &args, &self.disk.repo_dir, SHIP_WALL) {
            Ok(out) => out,
            Err(why) => {
                let why = format!("greengate ship: {why}");
                return Asked::Wait { why, next };
            }
        };
        let cause =
            drive::ship_cause(&out.stderr).map_or_else(String::new, |why| format!(": {why}"));
        let why = format!("greengate ship exit {}{cause}", out.code);
        match drive::ship_exit(out.code) {
            ShipExit::Merged => Asked::Merged,
            ShipExit::Refused => Asked::Refused { why, next },
            ShipExit::Wait => Asked::Wait { why, next },
        }
    }

    /// Remembers the outcome before its event is made, so a pass that dies in
    /// between makes it next time.
    fn settle_ship(&mut self, row: &LaunchRow, outcome: ShipOutcome) {
        let now = self.now;
        let ships = &mut self.events.cluster.ships;
        let memo = ships.entry(row.session.clone()).or_insert(ShipMemo {
            first_asked: now,
            last_asked: now,
            outcome: None,
        });
        memo.outcome = Some(outcome.clone());
        if !self.dry_run {
            self.write_store();
            let line = match &outcome {
                ShipOutcome::Merged(url) => format!("shipped {} {url}", row.ticket),
                ShipOutcome::Refused(why) => format!("not shipped {}: {why}", row.ticket),
            };
            if let Err(error) = pass_log(&self.own_dir, &line) {
                self.warn(format!("could not write pass.log: {error}"));
            }
            self.report.say(line);
        }
        self.shipped_event(row, outcome);
    }

    pub(super) fn shipped_event(&mut self, row: &LaunchRow, outcome: ShipOutcome) {
        let (kind, detail) = match outcome {
            ShipOutcome::Merged(url) => (EventKind::Done, format!("DONE {url}")),
            ShipOutcome::Refused(detail) => (EventKind::Held, detail),
        };
        // The pass's refusal is the reason, not the session's hand-off line.
        // A refusal judged before holds were counted is history (see read.rs).
        if kind == EventKind::Held
            && self.open.contains(&row.ticket)
            && !self.events.events.contains_key(&row.session)
        {
            self.note_hold(&row.ticket, &row.session, None, &detail);
        }
        let event = Event {
            key: row.session.clone(),
            kind,
            ticket: Some(row.ticket.clone()),
            detail,
        };
        self.offer(&row.ticket, from_an_actor(event, self.slug));
    }

    pub(super) fn write_store(&mut self) {
        if self.dry_run {
            return;
        }
        if let Err(error) = self.events.write(&self.store_path) {
            self.warn(format!("could not write events.json: {error}"));
        }
    }
}
