//! The pull requests cluster actors handed to the drive (`HELD fork-pr`,
//! t58): at most one a pass is read from the forge and shipped, and each ends
//! as the `done` or `held` event of its launch.

use super::eligible::pass_log;
use super::Pass;
use greenlift_programme::programme::drive::{
    self, Decision, Event, EventKind, LaunchRow, ShipExit, ShipMemo, ShipOutcome,
};
use greenlift_programme::programme::reap::{self, Runner};
use greenlift_programme::programme::stranded::forge::Forge;
use std::path::PathBuf;
use std::time::Duration;

const SHIP_WALL: Duration = Duration::from_secs(10 * 60);

/// What one ask of a pull request gave.
enum Asked {
    Merged,
    Refused {
        why: String,
        /// The person is told the ship command.
        command: bool,
    },
    Wait {
        why: String,
        /// The pull request was read and is the actor's own, so the person
        /// may be told to ship it.
        own: bool,
    },
}

impl Asked {
    fn unread(why: String) -> Self {
        Self::Wait { why, own: false }
    }
}

/// One row whose pull request is still to be shipped.
struct Waits {
    row: LaunchRow,
    number: u64,
    url: String,
}

/// What a held or ended cluster session's event adds to its detail.
pub(super) fn cluster_note(slug: &str, id: &str) -> String {
    format!(
        "the session ran in a cluster actor; a ticket held for a tool the actor lacks gets \
         `place = \"mac\"` in docs/programmes/{slug}/{id}.md"
    )
}

fn clock(unix: i64) -> String {
    chrono::DateTime::from_timestamp(unix, 0)
        .map_or_else(|| "??:??".to_string(), |at| at.format("%H:%M").to_string())
}

impl Pass<'_> {
    /// Makes the event of an ended or held launch, or says why none is left
    /// to run.
    pub(super) fn offer(&mut self, ticket: &str, mut event: Event, in_cluster: bool) {
        if event.kind == EventKind::Done {
            self.done.insert(event.key.clone());
        } else if in_cluster {
            event.detail = format!("{}; {}", event.detail, cluster_note(self.slug, ticket));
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
            match memo.and_then(|memo| memo.outcome.clone()) {
                Some(outcome) => self.shipped_event(&row, outcome),
                None => {
                    let text = row.report.as_ref().map_or("", |report| &report.text);
                    match drive::reported_pr(text) {
                        Some(pr) => waiting.push(Waits {
                            number: pr.number,
                            url: pr.url.to_string(),
                            row,
                        }),
                        None => {
                            let why = format!("no pull request URL in its report: {text}");
                            self.settle_ship(&row, ShipOutcome::Refused(why));
                        }
                    }
                }
            }
        }
        waiting.sort_by_key(|one| {
            self.events
                .cluster
                .ships
                .get(&one.row.session)
                .map(|memo| memo.last_asked)
        });
        let mut waiting = waiting.into_iter();
        if let Some(first) = waiting.next() {
            self.ask_to_ship(first);
        }
        for other in waiting {
            let asked = self.events.cluster.ships.get(&other.row.session);
            let since = asked.map(|memo| memo.first_asked);
            self.say_waiting(
                &other.row.ticket,
                &other.url,
                "another is asked first",
                since,
            );
        }
    }

    fn say_waiting(&mut self, id: &str, url: &str, why: &str, since: Option<i64>) {
        self.cluster.waiting = true;
        let since = since.map_or_else(String::new, |at| format!(", asked since {} UTC", clock(at)));
        self.report
            .say(format!("waiting {id}: {url} ({why}){since}"));
    }

    fn ask_to_ship(&mut self, one: Waits) {
        let id = one.row.ticket.clone();
        if self.dry_run {
            self.report
                .say(format!("would ship {id} {url}", url = one.url));
            return;
        }
        if (self.interrupted)() {
            return;
        }
        let session = one.row.session.clone();
        let first_asked = self
            .events
            .cluster
            .ships
            .get(&session)
            .map_or(self.now, |memo| memo.first_asked);
        self.events.cluster.ships.insert(
            session,
            ShipMemo {
                first_asked,
                last_asked: self.now,
                outcome: None,
            },
        );
        self.write_store();
        let mut url = one.url.clone();
        let asked = match self.try_ship(&id, one.number, &mut url) {
            Asked::Wait { why, own } if drive::ship_overdue(first_asked, self.now) => {
                Asked::Refused {
                    why: format!("not shipped after 2 h: {why}"),
                    command: own,
                }
            }
            asked => asked,
        };
        let outcome = match asked {
            Asked::Wait { why, .. } => {
                return self.say_waiting(&id, &url, &why, Some(first_asked));
            }
            Asked::Merged => ShipOutcome::Merged(url),
            Asked::Refused { why, command } => {
                let next = if command {
                    format!(
                        " (cd {} && greengate ship {})",
                        self.disk.repo_dir.display(),
                        one.number
                    )
                } else {
                    String::new()
                };
                ShipOutcome::Refused(format!("{why}: {url}{next}"))
            }
        };
        self.settle_ship(&one.row, outcome);
    }

    /// Reads pull request `number` of the map's repository and ships it when
    /// it is the actor's own; `url` becomes the forge's once read.
    fn try_ship(&self, id: &str, number: u64, url: &mut String) -> Asked {
        let repo_dir = &self.disk.repo_dir;
        let entry = self.cluster.launchers.get(&self.repo);
        let Some(fork) = entry.and_then(|entry| entry.fork.as_deref()) else {
            return Asked::unread(format!(
                "no fork under [drive.cluster.{}] in machine.toml",
                self.repo
            ));
        };
        let netrc = std::env::var_os("HOME")
            .map_or_else(PathBuf::new, PathBuf::from)
            .join(".netrc");
        let read =
            Forge::open(&reap::Real, repo_dir, &netrc).and_then(|forge| forge.pull_request(number));
        let pr = match read {
            Ok(Some(pr)) => pr,
            Ok(None) => {
                return Asked::Refused {
                    why: format!("there is no pull request {number}"),
                    command: false,
                }
            }
            Err(error) => return Asked::unread(format!("unread: {error}")),
        };
        url.clone_from(&pr.url);
        let branch = format!("prog/{}/{id}", self.slug);
        if let Err(why) = drive::judge_fork_pr(&pr, fork, &branch) {
            return Asked::Refused {
                why,
                command: false,
            };
        }
        let number = number.to_string();
        let args = ["ship", &number, "--wait", "0", "--json"];
        let out = match reap::Real.run("greengate", &args, repo_dir, SHIP_WALL) {
            Ok(out) => out,
            Err(why) => {
                return Asked::Wait {
                    why: format!("greengate ship: {why}"),
                    own: true,
                }
            }
        };
        let said = out
            .stderr
            .lines()
            .rev()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map_or_else(String::new, |line| format!(": {line}"));
        let why = format!("greengate ship exit {}{said}", out.code);
        match drive::ship_exit(out.code) {
            ShipExit::Merged => Asked::Merged,
            ShipExit::Refused => Asked::Refused { why, command: true },
            ShipExit::Wait => Asked::Wait { why, own: true },
        }
    }

    /// Remembers the outcome before its event is made, so a pass that dies in
    /// between makes it next time.
    fn settle_ship(&mut self, row: &LaunchRow, outcome: ShipOutcome) {
        let now = self.now;
        self.events
            .cluster
            .ships
            .entry(row.session.clone())
            .or_insert(ShipMemo {
                first_asked: now,
                last_asked: now,
                outcome: None,
            })
            .outcome = Some(outcome.clone());
        if !self.dry_run {
            self.write_store();
            if let ShipOutcome::Merged(url) = &outcome {
                let line = format!("shipped {} {url}", row.ticket);
                if let Err(error) = pass_log(&self.own_dir, &line) {
                    self.warn(format!("could not write pass.log: {error}"));
                }
                self.report.say(line);
            }
        }
        self.shipped_event(row, outcome);
    }

    fn shipped_event(&mut self, row: &LaunchRow, outcome: ShipOutcome) {
        let (kind, detail) = match outcome {
            ShipOutcome::Merged(url) => (EventKind::Done, format!("DONE {url}")),
            ShipOutcome::Refused(detail) => (EventKind::Held, detail),
        };
        let event = Event {
            key: row.session.clone(),
            kind,
            ticket: Some(row.ticket.clone()),
            detail,
        };
        self.offer(&row.ticket, event, true);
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
