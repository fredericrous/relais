//! A map's `pause` key, resolved to held or lifted: the one rule every
//! reader of a programme uses. A day lifts on that day; a ticket lifts when
//! its file reads `status = "closed"` on its repository's origin. A ticket
//! that cannot be read keeps the pause and says why (it fails closed).

use std::path::Path;

use chrono::NaiveDate;

use super::load::{checkout_named, read_at_origin, Programme};
use super::model::{Pause, Status, Until};
use super::parse::parse_ticket;

/// A pause that has not lifted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    pub reason: String,
    /// `until` as the key writes it.
    pub until: String,
    /// Why the `until` ticket could not be read, when that is what holds it.
    pub unreadable: Option<String>,
}

impl Held {
    /// `<reason> (until <until>)`, with the unreadable note after.
    pub fn line(&self) -> String {
        let note = self.unreadable.as_ref().map_or_else(String::new, |why| {
            format!("; {} cannot be read: {why}", self.until)
        });
        format!("{} (until {}{note})", self.reason, self.until)
    }
}

impl Programme {
    /// What holds the programme back, when its map's `pause` has not
    /// lifted today: `None` for a map with no pause or a lifted one. Reads
    /// a ticket `until` on its origin each call, so a command calls it once.
    pub fn paused(&self, gate: &super::gitgate::Gate, today: NaiveDate) -> Option<Held> {
        held(gate, self.map.pause.as_ref()?, &self.root, today)
    }
}

/// The directory of the repository a pause's ticket is in, as [`held`]
/// resolves it.
pub fn repository_named(
    gate: &super::gitgate::Gate,
    root: &Path,
    repo: &str,
) -> Result<String, String> {
    checkout_named(gate, root, repo)
}

/// `Some` while `pause` holds on `today`; `root` is the directory whose
/// children are the repositories (the map's repository's parent).
pub fn held(
    gate: &super::gitgate::Gate,
    pause: &Pause,
    root: &Path,
    today: NaiveDate,
) -> Option<Held> {
    let held = |unreadable| Held {
        reason: pause.reason.clone(),
        until: pause.until.label(),
        unreadable,
    };
    match &pause.until {
        Until::Date(day) => (today < *day).then(|| held(None)),
        Until::Ticket { repo, slug, id } => {
            let path = format!("docs/programmes/{slug}/{id}.md");
            // Never hand git an unresolved directory: it would search the
            // ancestors and could read another repository's ticket.
            let dir = match checkout_named(gate, root, repo) {
                Ok(dir) => dir,
                Err(why) => return Some(held(Some(why))),
            };
            // Removed to make room (t71): the next drive clones it back.
            if !root.join(&dir).exists() {
                let why = format!(
                    "{dir} is not on disk; {}",
                    super::repos::clone_command(&root.join(&dir))
                );
                return Some(held(Some(why)));
            }
            let looked = if dir == *repo {
                String::new()
            } else {
                format!("in `{dir}`, ")
            };
            match read_at_origin(gate, &root.join(&dir), &path) {
                Err(why) => Some(held(Some(format!("{looked}{why}")))),
                Ok(text) => match parse_ticket(id, &text).0 {
                    Some(ticket) if ticket.status == Status::Closed => None,
                    Some(_) => Some(held(None)),
                    None => Some(held(Some(format!("{looked}{path} does not parse")))),
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
    }

    fn pause(until: &str) -> Pause {
        Pause {
            reason: "wait".into(),
            until: Until::parse(until).unwrap(),
        }
    }

    fn git(dir: &Path, args: &[&str]) {
        let out = greenlift_core::git::git_command(dir)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    }

    /// `<root>/<repo>` with a ticket of the given status committed on a
    /// branch published as `origin/main`.
    fn repo_with_ticket(root: &Path, repo: &str, status: &str) {
        let dir = root.join(repo);
        let tickets = dir.join("docs/programmes/prog");
        std::fs::create_dir_all(&tickets).unwrap();
        git(&dir, &["init", "-q", "-b", "main"]);
        std::fs::write(
            tickets.join("t1.md"),
            format!("+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"{status}\"\n+++\n# T\n"),
        )
        .unwrap();
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "x"]);
        git(&dir, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    }

    #[test]
    fn a_day_holds_until_it_arrives() {
        let root = Path::new("/nonexistent");
        let p = pause("2026-12-20");
        assert!(held(
            &super::super::gitgate::Gate::new(4),
            &p,
            root,
            day("2026-12-19")
        )
        .is_some());
        assert_eq!(
            held(
                &super::super::gitgate::Gate::new(4),
                &p,
                root,
                day("2026-12-20")
            ),
            None
        );
        assert_eq!(
            held(
                &super::super::gitgate::Gate::new(4),
                &p,
                root,
                day("2027-01-01")
            ),
            None
        );
    }

    #[test]
    fn a_ticket_holds_while_open_and_lifts_when_closed_on_its_origin() {
        let temp = greenlift_core::test_support::short_temp_dir("pause");
        repo_with_ticket(&temp, "other", "open");
        let p = pause("other:prog/t1");
        let h = held(
            &super::super::gitgate::Gate::new(4),
            &p,
            &temp,
            day("2026-12-06"),
        )
        .unwrap();
        assert_eq!(h.unreadable, None);
        assert_eq!(h.line(), "wait (until other:prog/t1)");
        repo_with_ticket(&temp.join("two"), "other", "closed");
        let p = pause("other:prog/t1");
        assert_eq!(
            held(
                &super::super::gitgate::Gate::new(4),
                &p,
                &temp.join("two"),
                day("2026-12-06")
            ),
            None
        );
    }

    fn held_on(root: &Path, until: &str) -> Option<Held> {
        held(
            &super::super::gitgate::Gate::new(4),
            &pause(until),
            root,
            day("2026-12-06"),
        )
    }

    #[test]
    fn a_renamed_checkout_answers_an_until_ticket_and_a_twin_keeps_the_pause() {
        let temp = greenlift_core::test_support::short_temp_dir("pause-renamed");
        repo_with_ticket(&temp, "new-name", "closed");
        git(
            &temp.join("new-name"),
            &["remote", "add", "origin", "git@host:owner/old-name.git"],
        );
        assert_eq!(held_on(&temp, "old-name:prog/t1"), None);
        let absent = held_on(&temp, "old-name:prog/t9").unwrap();
        assert!(absent.unreadable.unwrap().starts_with("in `new-name`, "));

        repo_with_ticket(&temp, "twin", "closed");
        git(
            &temp.join("twin"),
            &["remote", "add", "origin", "https://host/owner/old-name"],
        );
        let ambiguous = held_on(&temp, "old-name:prog/t1").unwrap();
        assert!(ambiguous
            .unreadable
            .unwrap()
            .contains("nor the origin of exactly one"));
    }

    #[test]
    fn an_unresolved_directory_inside_a_repository_never_reads_it() {
        let temp = greenlift_core::test_support::short_temp_dir("pause-ancestor");
        repo_with_ticket(&temp, "outer", "closed");
        let root = temp.join("outer");
        std::fs::create_dir(root.join("old-name")).unwrap();
        let held = held_on(&root, "old-name:prog/t1").unwrap();
        assert!(held
            .unreadable
            .unwrap()
            .contains("nor the origin of exactly one"));
    }

    #[test]
    fn an_unreadable_repository_or_ticket_holds_and_says_why() {
        let temp = greenlift_core::test_support::short_temp_dir("pause");
        let missing = held(
            &super::super::gitgate::Gate::new(4),
            &pause("nowhere:prog/t1"),
            &temp,
            day("2026-12-06"),
        )
        .unwrap();
        assert!(missing.unreadable.is_some());
        assert!(missing.line().contains("cannot be read"));
        repo_with_ticket(&temp, "other", "closed");
        let absent = held(
            &super::super::gitgate::Gate::new(4),
            &pause("other:prog/t9"),
            &temp,
            day("2026-12-06"),
        )
        .unwrap();
        assert!(absent.unreadable.is_some());
    }
}
