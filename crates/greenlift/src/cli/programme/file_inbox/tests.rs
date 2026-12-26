//! The run against a fake port: no process, no forge.

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use greenlift_core::test_support::{short_temp_dir, TempDir};
use greenlift_programme::programme::ids::Reserved;

use super::*;

/// How the fake's publish ends.
#[derive(Debug, Clone, Copy, Default)]
enum PublishEnd {
    #[default]
    Opened,
    Refused,
}

#[derive(Default)]
struct Fake {
    tickets: Vec<(String, String)>,
    reservations: Vec<(String, String, String)>,
    reserved: usize,
    published: usize,
    unpublished: usize,
    unreachable_from: Option<usize>,
    fail_commit: bool,
    panic_after_commit: bool,
    publish_end: PublishEnd,
    /// Raised while publishing, as a signal would be.
    signal_on_publish: Option<Rc<Cell<bool>>>,
    /// Appended to this file while a ticket is committed.
    append: Option<(PathBuf, String)>,
}

impl InboxPort for Fake {
    fn refresh(&mut self, _: &BTreeSet<String>) -> Result<(), PortError> {
        Ok(())
    }

    fn map_state(&self, slug: &str) -> Result<MapState, PortError> {
        Ok(match slug {
            "follow-ups" | "demo" => MapState::Open,
            "shut" => MapState::Closed,
            _ => MapState::Missing,
        })
    }

    fn held(&self, _: &str, name_slug: &str) -> Result<Vec<Held>, PortError> {
        let tickets = self
            .tickets
            .iter()
            .filter(|(stem, _)| stem.ends_with(name_slug))
            .map(|(stem, body)| Held::Ticket {
                stem: stem.clone(),
                body: body.clone(),
            });
        let open = self
            .reservations
            .iter()
            .filter(|(pair, _, _)| {
                !self
                    .tickets
                    .iter()
                    .any(|(stem, _)| stem.starts_with(pair.as_str()))
            })
            .map(|(pair, name, session)| Held::Reservation {
                pair: pair.clone(),
                name: name.clone(),
                session: session.clone(),
            });
        Ok(tickets.chain(open).collect())
    }

    fn reserve(&mut self, _: &str, _: &str, name: &str) -> Result<Reserved, Failure> {
        if self
            .unreachable_from
            .is_some_and(|from| self.reserved >= from)
        {
            return Err(Failure::Unreachable {
                tries: 1,
                cause: "down".into(),
            });
        }
        self.reserved += 1;
        let pair = format!("pair-{}", self.reserved);
        self.reservations
            .push((pair.clone(), name.into(), "file-inbox:aaaaaaaa".into()));
        Ok(Reserved { pair, tries: 1 })
    }

    fn commit_ticket(&mut self, _: &str, stem: &str, text: &str) -> Result<(), PortError> {
        if self.fail_commit {
            return Err(PortError("hook refused".into()));
        }
        if let Some((path, line)) = self.append.take() {
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .expect("append");
            writeln!(file, "{line}").expect("appended");
        }
        self.tickets.push((stem.into(), text.into()));
        self.unpublished += 1;
        assert!(!self.panic_after_commit, "killed");
        Ok(())
    }

    fn pending_branch(&self) -> Result<Option<String>, PortError> {
        Ok((self.unpublished > 0).then(|| "chore/file-inbox-x".to_string()))
    }

    fn publish(&mut self) -> Result<Publication, PortError> {
        self.published += 1;
        if let Some(signal) = &self.signal_on_publish {
            signal.set(true);
        }
        match self.publish_end {
            PublishEnd::Refused => Err(PortError("push refused".into())),
            PublishEnd::Opened => {
                self.unpublished = 0;
                Ok(Publication {
                    published: Published::PullRequest("https://forge/pr/1".into()),
                    worktree_left: None,
                })
            }
        }
    }
}

#[derive(Default)]
struct Captured {
    data: Vec<String>,
    said: Vec<String>,
}

impl Talk for Captured {
    fn data(&mut self, text: &str) -> Result<(), CliError> {
        self.data.push(text.into());
        Ok(())
    }

    fn say(&mut self, text: &str) {
        self.said.push(text.into());
    }
}

struct World {
    scratch: TempDir,
}

impl World {
    fn new(tag: &str, inbox_text: &str) -> Self {
        let world = Self {
            scratch: short_temp_dir(&format!("inbox-{tag}")),
        };
        std::fs::create_dir_all(inbox::inbox_dir(&world.scratch)).expect("dir");
        std::fs::write(inbox::inbox_path(&world.scratch), inbox_text).expect("inbox");
        world
    }

    fn inbox(&self) -> Option<String> {
        std::fs::read_to_string(inbox::inbox_path(&self.scratch)).ok()
    }

    fn claimed(&self) -> Option<String> {
        std::fs::read_to_string(inbox::claimed_path(&self.scratch)).ok()
    }

    fn settings(&self) -> Settings {
        Settings {
            common_dir: self.scratch.to_path_buf(),
            repository: "alpha".into(),
            remote: "origin".into(),
            session8: "aaaaaaaa".into(),
            today: NaiveDate::from_ymd_opt(2026, 12, 24).expect("date"),
            default_slug: "follow-ups".into(),
            claimants: Claimants::OursAndOrphans,
            format: Format::Text,
            rerun: "greenlift programme file-inbox".into(),
        }
    }

    fn run(&self, fake: &mut Fake) -> (Result<CliOutcome, CliError>, Captured) {
        let mut talk = Captured::default();
        let outcome = file(fake, &self.settings(), &mut talk, &|| None);
        (outcome, talk)
    }
}

const TWO: &str = "2026-12-24 aaaaaaaa First thing\n2026-12-24 aaaaaaaa Second thing\n";

fn code(outcome: Result<CliOutcome, CliError>) -> CliOutcome {
    outcome.expect("an outcome")
}

#[test]
fn a_second_run_files_nothing() {
    let world = World::new("twice", TWO);
    let mut fake = Fake::default();
    let (first, talk) = world.run(&mut fake);
    assert_eq!(code(first), CliOutcome::Accepted);
    assert_eq!(
        talk.data,
        [
            "pair-1\tdocs/programmes/follow-ups/pair-1-first-thing.md",
            "pair-2\tdocs/programmes/follow-ups/pair-2-second-thing.md",
        ]
    );
    assert_eq!(world.claimed(), None);
    std::fs::write(inbox::inbox_path(&world.scratch), TWO).expect("requeued");
    let (second, talk) = world.run(&mut fake);
    assert_eq!(code(second), CliOutcome::Accepted);
    assert!(talk.data.is_empty(), "{:?}", talk.data);
    assert_eq!(
        (fake.reserved, fake.tickets.len(), fake.published),
        (2, 2, 1)
    );
}

#[test]
fn a_kill_between_commit_and_removal_is_resumed_without_a_new_ticket() {
    let world = World::new("kill", "2026-12-24 aaaaaaaa First thing\n");
    let mut fake = Fake {
        panic_after_commit: true,
        ..Fake::default()
    };
    let killed = catch_unwind(AssertUnwindSafe(|| world.run(&mut fake)));
    assert!(killed.is_err());
    assert_eq!(
        world.claimed().as_deref(),
        Some("2026-12-24 aaaaaaaa First thing\n")
    );
    fake.panic_after_commit = false;
    let (rerun, talk) = world.run(&mut fake);
    assert_eq!(code(rerun), CliOutcome::Accepted);
    assert!(talk.said.iter().any(|line| line.starts_with("resuming ")));
    assert_eq!(world.claimed(), None);
    assert_eq!(
        (fake.reserved, fake.tickets.len(), fake.published),
        (1, 1, 1)
    );
}

#[test]
fn a_failed_commit_is_committed_under_the_same_pair_on_rerun() {
    let world = World::new("commit", "2026-12-24 aaaaaaaa First thing\n");
    let mut fake = Fake {
        fail_commit: true,
        ..Fake::default()
    };
    let (failed, _) = world.run(&mut fake);
    assert!(failed.is_err());
    fake.fail_commit = false;
    let (rerun, _) = world.run(&mut fake);
    assert_eq!(code(rerun), CliOutcome::Accepted);
    assert_eq!(fake.reserved, 1);
    assert_eq!(fake.tickets[0].0, "pair-1-first-thing");
}

#[test]
fn another_new_ticket_reservation_of_the_name_is_not_taken_over() {
    let world = World::new("theirs", "2026-12-24 aaaaaaaa First thing\n");
    let mut fake = Fake::default();
    fake.reservations.push((
        "pair-theirs".into(),
        "First thing".into(),
        "some-session".into(),
    ));
    let (outcome, _) = world.run(&mut fake);
    assert_eq!(code(outcome), CliOutcome::Accepted);
    assert_eq!(fake.reserved, 1);
    assert_eq!(fake.tickets[0].0, "pair-1-first-thing");
}

#[test]
fn an_unreachable_forge_keeps_the_line() {
    let world = World::new("down", TWO);
    let mut fake = Fake {
        unreachable_from: Some(0),
        ..Fake::default()
    };
    let (outcome, talk) = world.run(&mut fake);
    assert_eq!(code(outcome), CliOutcome::ForgeUnreachable);
    assert_eq!(world.inbox().as_deref(), Some(TWO));
    assert_eq!(world.claimed(), None);
    assert!(talk
        .said
        .contains(&"kept: forge unreachable: 2026-12-24 aaaaaaaa First thing".to_string()));
    assert_eq!(
        talk.said.last().map(String::as_str),
        Some("rerun: greenlift programme file-inbox")
    );
}

#[test]
fn a_mixed_outcome_appends_kept_lines_after_a_line_appended_meanwhile() {
    let world = World::new(
        "mixed",
        "2026-12-24 aaaaaaaa First thing\n2026-12-24 bbbbbbbb Theirs\nnonsense\n2026-12-24 aaaaaaaa new-ticket shut: Closed\n",
    );
    let mut fake = Fake {
        append: Some((
            inbox::inbox_path(&world.scratch),
            "2026-12-24 cccccccc Late".into(),
        )),
        ..Fake::default()
    };
    let (outcome, talk) = world.run(&mut fake);
    assert_eq!(code(outcome), CliOutcome::PartlyFiled);
    assert_eq!(
        world.inbox().as_deref(),
        Some("2026-12-24 cccccccc Late\n2026-12-24 bbbbbbbb Theirs\nnonsense\n2026-12-24 aaaaaaaa new-ticket shut: Closed\n")
    );
    assert!(talk
        .said
        .contains(&"file-inbox filed=1 already=0 kept=3".to_string()));
}

#[test]
fn a_signal_stops_before_the_next_line_and_before_publishing() {
    let world = World::new("signal", TWO);
    let mut fake = Fake::default();
    let asked = Cell::new(0);
    let mut talk = Captured::default();
    let cancel = || {
        asked.set(asked.get() + 1);
        (asked.get() > 1).then_some(Interrupt::Int)
    };
    let outcome = file(&mut fake, &world.settings(), &mut talk, &cancel);
    assert_eq!(code(outcome), CliOutcome::Sigint);
    assert_eq!((fake.tickets.len(), fake.published), (1, 0));
    assert_eq!(
        world.claimed().as_deref(),
        Some("2026-12-24 aaaaaaaa Second thing\n")
    );
    assert!(talk
        .said
        .contains(&"resume: greenlift programme file-inbox".to_string()));
}

#[test]
fn a_dry_run_changes_no_file() {
    let world = World::new("dry", TWO);
    let fake = Fake::default();
    let mut talk = Captured::default();
    let outcome = preview(&fake, &world.settings(), &mut talk);
    assert_eq!(code(outcome), CliOutcome::Accepted);
    assert_eq!(world.inbox().as_deref(), Some(TWO));
    assert_eq!(world.claimed(), None);
    assert!(!inbox::lock_path(&world.scratch).exists());
    assert_eq!(talk.data.len(), 2);
    assert!(talk
        .said
        .contains(&"file-inbox filed=0 already=0 kept=0 would_file=2".to_string()));
    assert_eq!(talk.data[0], "would_file\tfollow-ups\tFirst thing");
}

#[test]
fn a_held_lock_blocks_the_run() {
    let world = World::new("lock", TWO);
    let _held = LockFile::try_acquire_private(&inbox::lock_path(&world.scratch))
        .expect("lock file")
        .expect("free");
    let (outcome, _) = world.run(&mut Fake::default());
    assert_eq!(code(outcome), CliOutcome::Blocked);
    assert_eq!(world.inbox().as_deref(), Some(TWO));
}

#[test]
fn lines_of_one_name_and_different_text_are_each_filed() {
    let world = World::new(
        "namesake",
        "2026-12-24 aaaaaaaa First thing. Alpha\n2026-12-24 aaaaaaaa First thing. Beta\n",
    );
    let mut fake = Fake::default();
    // A ticket whose Question only contains the first line's text.
    fake.tickets.push((
        "pair-old-first-thing".into(),
        "## Question\n\nFirst thing. Alpha and more\n".into(),
    ));
    let (outcome, _) = world.run(&mut fake);
    assert_eq!(code(outcome), CliOutcome::Accepted);
    assert_eq!((fake.reserved, fake.tickets.len()), (2, 3));
}

fn run_signalled_during_publish(publish_end: PublishEnd) -> (CliOutcome, Vec<String>) {
    let world = World::new(&format!("publish-{publish_end:?}"), TWO);
    let signal = Rc::new(Cell::new(false));
    let mut fake = Fake {
        publish_end,
        signal_on_publish: Some(Rc::clone(&signal)),
        ..Fake::default()
    };
    let mut talk = Captured::default();
    let cancel = || signal.get().then_some(Interrupt::Int);
    let outcome = file(&mut fake, &world.settings(), &mut talk, &cancel);
    assert_eq!(fake.published, 1);
    (code(outcome), talk.said)
}

#[test]
fn a_signal_during_a_publish_that_succeeds_interrupts_the_run() {
    let (outcome, said) = run_signalled_during_publish(PublishEnd::Opened);
    assert_eq!(outcome, CliOutcome::Sigint);
    assert!(said.contains(&"greenlift: interrupted; no line is left unfiled".to_string()));
    assert!(said.contains(&"resume: greenlift programme file-inbox".to_string()));
}

#[test]
fn a_signal_during_a_publish_that_fails_interrupts_the_run() {
    let (outcome, said) = run_signalled_during_publish(PublishEnd::Refused);
    assert_eq!(outcome, CliOutcome::Sigint);
    assert!(said.iter().any(|line| line.contains("push refused")));
    assert!(said.contains(&"file-inbox filed=2 already=0 kept=0".to_string()));
}

#[test]
fn a_failed_publish_still_prints_the_summary() {
    let world = World::new("unpublished", TWO);
    let mut fake = Fake {
        publish_end: PublishEnd::Refused,
        ..Fake::default()
    };
    let (outcome, talk) = world.run(&mut fake);
    assert!(outcome.is_err());
    assert!(talk
        .said
        .contains(&"file-inbox filed=2 already=0 kept=0".to_string()));
}

/// Stdout is closed, as when the reader of a pipe left.
#[derive(Default)]
struct ClosedStdout(Captured);

impl Talk for ClosedStdout {
    fn data(&mut self, _text: &str) -> Result<(), CliError> {
        Err(port_failure(PortError("stdout is closed".into())))
    }

    fn say(&mut self, text: &str) {
        self.0.say(text);
    }
}

#[test]
fn a_closed_stdout_does_not_hide_a_failed_publish() {
    // No line to file: the commits of an earlier run wait to be published.
    let world = World::new("closed-stdout", "");
    let mut fake = Fake {
        unpublished: 1,
        publish_end: PublishEnd::Refused,
        ..Fake::default()
    };
    let settings = Settings {
        format: Format::Json,
        ..world.settings()
    };
    let error = file(&mut fake, &settings, &mut ClosedStdout::default(), &|| None)
        .expect_err("the publish failed");
    assert!(error.to_string().contains("push refused"), "{error}");
}

#[test]
fn the_body_of_a_filed_line_holds_it_as_its_question() {
    let text = "Fix the queue. It stalls: \"why\"";
    let line = parse_line(&format!("2026-12-24 aaaaaaaa {text}")).expect("a line");
    let wanted = Wanted {
        asked: asked(&line.text).expect("a name"),
        line,
        slug: "follow-ups".into(),
        slug_from: SlugFrom::Flag,
    };
    assert_eq!(
        question_of(&body_of(&wanted, "demo")).as_deref(),
        Some(text)
    );
}
