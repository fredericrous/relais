//! A hold due for review ([`Standing::Review`]) is paged once: the drive
//! pass appends one `hold_review` line to `events.jsonl` per ticket and
//! review-by date, naming its reason and the unmerged work of its branch,
//! and keeps what it paged in a marker file of its own.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;

use super::analysis::branch_name;
use super::analysis::{ReviewBy, Standing, TicketHold};
use super::gitgate::Gate;
use super::load::{unmerged_on_origin, Programme};

/// The marker file, under the programme's own state directory.
pub const MARKER: &str = "hold_review";

/// One ticket whose hold waits on a decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Due {
    pub ticket: String,
    pub name: String,
    pub reason: String,
    /// The review-by day, `person` or `unreadable`: what makes the page.
    pub key: String,
    pub person: bool,
    /// The ticket file, for the person to edit.
    pub file: String,
    /// Each repository's `origin/prog/<slug>/<id>`, as [`branch_line`] says.
    pub branch: String,
}

/// The review key of a hold: its day, else `person` or `unreadable`.
pub fn key_of(hold: &TicketHold) -> String {
    match &hold.review {
        ReviewBy::Day(day) => day.format("%Y-%m-%d").to_string(),
        ReviewBy::Person => "person".to_string(),
        ReviewBy::Unreadable(_) => "unreadable".to_string(),
    }
}

/// The tickets of `programme` whose hold is due for review.
pub fn due(gate: &Gate, programme: &Programme, standings: &BTreeMap<String, Standing>) -> Vec<Due> {
    programme
        .tickets
        .values()
        .filter_map(|ticket| match standings.get(&ticket.id) {
            Some(Standing::Review(hold)) => Some(Due {
                ticket: ticket.id.clone(),
                name: ticket.name.clone(),
                reason: match &hold.review {
                    ReviewBy::Unreadable(why) => {
                        format!("{}; its hold date cannot be read: {why}", hold.summary())
                    }
                    ReviewBy::Day(_) | ReviewBy::Person => hold.summary(),
                },
                key: key_of(hold),
                person: hold.person(),
                file: programme
                    .dir
                    .join(format!("{}.md", ticket.id))
                    .display()
                    .to_string(),
                branch: branch_line(gate, programme, &ticket.id),
            }),
            Some(
                Standing::Frontier
                | Standing::Blocked(_)
                | Standing::Waiting(_)
                | Standing::InFlight { .. }
                | Standing::Held(_)
                | Standing::Closed
                | Standing::OutOfScope,
            )
            | None => None,
        })
        .collect()
}

/// `prog/<slug>/<id> (<repo>: <n> unmerged commits; …)`, the branch named
/// once, then each repository it may live in (the map's, then its `repos`):
/// `<repo>: none` where no `origin/prog/<slug>/<id>` exists, `<repo>:
/// unknown (<why>)` where it cannot be read: never `none` for a read that
/// failed.
pub fn branch_line(gate: &Gate, programme: &Programme, id: &str) -> String {
    let branch = branch_name(&programme.slug, id);
    let mut names = vec![programme.default_repo()];
    let named = programme
        .tickets
        .get(id)
        .map(|ticket| programme.repos_of(gate, ticket));
    match named {
        Some(Ok(repos)) => names.extend(repos),
        Some(Err(error)) => return format!("{branch} (unknown: {error})"),
        None => {}
    }
    let mut seen = BTreeSet::new();
    let parts: Vec<String> = names
        .into_iter()
        .filter(|name| seen.insert(name.clone()))
        .map(|name| {
            let dir = super::pause::repository_named(gate, &programme.root, &name)
                .map(|dir| programme.root.join(dir));
            let read = dir.and_then(|dir| unmerged_on_origin(gate, &dir, &branch));
            match read {
                Ok(None) => format!("{name}: none"),
                Ok(Some(0)) => format!("{name}: no unmerged commit"),
                Ok(Some(1)) => format!("{name}: 1 unmerged commit"),
                Ok(Some(count)) => format!("{name}: {count} unmerged commits"),
                Err(why) => format!("{name}: unknown ({why})"),
            }
        })
        .collect();
    format!("{branch} ({})", parts.join("; "))
}

/// What a page is about: the map, as the pager and the digest name it.
pub struct Map<'a> {
    /// The map repository's claim key: two repositories' maps of one slug
    /// page apart.
    pub repo_key: &'a str,
    /// `<repo>/<slug>`.
    pub label: &'a str,
    pub slug: &'a str,
}

/// Appends one `hold_review` line per due ticket not paged for its key yet,
/// then rewrites the marker with the due tickets alone, so a ticket that
/// leaves review drops out of it and is paged again if it comes back. The
/// event goes first, then the marker (temp file and rename): a crash between
/// them repeats one event and loses none, and an unreadable marker counts as
/// unseen.
pub fn note(state_dir: &Path, own_dir: &Path, map: &Map<'_>, dues: &[Due]) -> io::Result<()> {
    let marker = own_dir.join(MARKER);
    let seen: BTreeSet<String> = std::fs::read_to_string(&marker)
        .map(|text| text.lines().map(str::to_string).collect())
        .unwrap_or_default();
    let line_of = |due: &Due| format!("{}\t{}", due.ticket, due.key);
    for due in dues.iter().filter(|due| !seen.contains(&line_of(due))) {
        let event = serde_json::json!({
            "at": super::orchestrator::now_rfc3339(),
            "kind": "hold_review",
            "repo_key": map.repo_key,
            "programme": map.slug,
            "programme_label": map.label,
            "ticket": due.ticket,
            "name": due.name,
            "reason": due.reason,
            "review_by": due.key,
            "person": due.person,
            "branch": due.branch,
            "file": due.file,
        });
        super::orchestrator::append_json(state_dir, &event)?;
    }
    if dues.is_empty() {
        return match std::fs::remove_file(&marker) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }
    std::fs::create_dir_all(own_dir)?;
    let temp = own_dir.join(format!("{MARKER}.tmp"));
    let text: String = dues
        .iter()
        .map(|due| format!("{}\n", line_of(due)))
        .collect();
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, &marker)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn due(ticket: &str, key: &str) -> Due {
        Due {
            ticket: ticket.into(),
            name: "T".into(),
            reason: "on other:p/t1".into(),
            key: key.into(),
            person: false,
            file: "docs/programmes/p/t.md".into(),
            branch: "relais: none".into(),
        }
    }

    fn events(state: &Path) -> Vec<serde_json::Value> {
        std::fs::read_to_string(super::super::orchestrator::events_path(state))
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    use crate::programme::analysis::Standing;
    use chrono::TimeZone;

    /// git in `dir`, its commits dated `date` (`YYYY-MM-DD`) when given.
    fn git(dir: &Path, date: Option<&str>, args: &[&str]) {
        let mut command = greenlift_core::git::git_command(dir);
        command.args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ]);
        if let Some(date) = date {
            let at = format!("{date}T12:00:00Z");
            command
                .env("GIT_COMMITTER_DATE", &at)
                .env("GIT_AUTHOR_DATE", &at);
        }
        let out = command.args(args).output().unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// Writes `path` under `repo`, commits it on `date` and publishes the
    /// commit as `origin/main`.
    fn commit(repo: &Path, path: &str, text: &str, date: &str) {
        let file = repo.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, text).unwrap();
        git(repo, Some(date), &["add", "."]);
        git(repo, Some(date), &["commit", "-q", "-m", "x"]);
        git(
            repo,
            None,
            &["update-ref", "refs/remotes/origin/main", "HEAD"],
        );
    }

    fn ticket(status: &str, keys: &str, body: &str) -> String {
        format!("+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"{status}\"\n{keys}+++\n# T\n\n## Question\n\nq\n{body}")
    }

    const MAP: &str = "+++\nstatus = \"standing\"\n+++\n## Destination\nx\n";

    fn noon(date: &str) -> i64 {
        let day = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap();
        chrono::Utc
            .from_utc_datetime(&day.and_hms_opt(12, 0, 0).unwrap())
            .timestamp()
    }

    /// `<root>/other` holds ticket `p/t1`; `<root>/home` holds map `m` with
    /// ticket `h`, held on `other:p/t1`, its hold committed on 2026-12-01.
    fn world() -> greenlift_core::test_support::TempDir {
        let root = greenlift_core::test_support::short_temp_dir("hold-world");
        for repo in ["other", "home"] {
            std::fs::create_dir_all(root.join(repo)).unwrap();
            git(&root.join(repo), None, &["init", "-q", "-b", "main"]);
        }
        commit(
            &root.join("other"),
            "docs/programmes/p/t1.md",
            &ticket("open", "", ""),
            "2026-12-01",
        );
        commit(
            &root.join("home"),
            "docs/programmes/m/map.md",
            MAP,
            "2026-12-01",
        );
        let held = ticket("open", "held_on = [\"other:p/t1\"]\n", "");
        commit(
            &root.join("home"),
            "docs/programmes/m/h.md",
            &held,
            "2026-12-01",
        );
        root
    }

    fn standing(root: &Path, date: &str) -> Standing {
        let gate = Gate::new(4);
        let programme = Programme::load(&gate, &root.join("home/docs/programmes/m")).unwrap();
        programme
            .standings(
                &gate,
                None,
                &crate::programme::waits::Waits::default(),
                noon(date),
            )
            .unwrap()
            .remove("h")
            .unwrap()
    }

    #[test]
    fn a_ticket_held_on_another_repository_is_ready_once_that_ticket_closes() {
        let root = world();
        assert!(matches!(standing(&root, "2026-12-05"), Standing::Held(_)));
        // The cause closes on its origin; the held ticket is not edited.
        commit(
            &root.join("other"),
            "docs/programmes/p/t1.md",
            &ticket("closed", "", ""),
            "2026-12-06",
        );
        assert_eq!(standing(&root, "2026-12-06"), Standing::Frontier);
    }

    #[test]
    fn a_held_on_that_never_closes_is_reviewed_and_paged_with_its_branch() {
        let root = world();
        assert!(matches!(standing(&root, "2026-12-08"), Standing::Held(_)));
        let Standing::Review(hold) = standing(&root, "2026-12-09") else {
            panic!("past 2026-12-08 the hold waits on a decision")
        };
        assert_eq!(key_of(&hold), "2026-12-08");
        // Unmerged work on the ticket's branch, in the map's repository.
        let home = root.join("home");
        git(&home, None, &["checkout", "-q", "-b", "prog/m/h"]);
        commit(&home, "work.txt", "w", "2026-12-02");
        git(
            &home,
            None,
            &["update-ref", "refs/remotes/origin/prog/m/h", "HEAD"],
        );
        git(
            &home,
            None,
            &["update-ref", "refs/remotes/origin/main", "main"],
        );
        git(&home, None, &["checkout", "-q", "main"]);
        let gate = Gate::new(4);
        let programme = Programme::load(&gate, &home.join("docs/programmes/m")).unwrap();
        assert_eq!(
            branch_line(&gate, &programme, "h"),
            "prog/m/h (home: 1 unmerged commit)"
        );
    }

    #[test]
    fn a_held_on_naming_a_missing_repository_holds_and_says_why() {
        let root = world();
        let held = ticket("open", "held_on = [\"gone:p/t1\"]\n", "");
        commit(
            &root.join("home"),
            "docs/programmes/m/h.md",
            &held,
            "2026-12-01",
        );
        let Standing::Held(hold) = standing(&root, "2026-12-02") else {
            panic!("an unreadable cause keeps the hold")
        };
        let [cause] = hold.on.as_slice() else {
            panic!("{hold:?}")
        };
        assert_eq!(cause.label, "gone:p/t1");
        assert!(cause.unreadable.is_some(), "{cause:?}");
        assert!(
            hold.summary().starts_with("on gone:p/t1 (cannot be read: "),
            "{}",
            hold.summary()
        );
    }

    /// Pins the recorded gap (plan: Stranded-work answer): the frontier reads
    /// a ticket's `prog/` branch in the map's repository only, so a branch in
    /// a repository the ticket's `repos` names leaves it out of flight. The
    /// `hold_review` page names that branch instead. A fix changes this test.
    #[test]
    fn a_branch_in_another_repository_is_not_in_flight_but_its_page_names_it() {
        let root = world();
        let home = root.join("home");
        let held = ticket(
            "open",
            "repos = [\"other\"]\nheld_on = [\"other:p/t1\"]\n",
            "",
        );
        commit(&home, "docs/programmes/m/h.md", &held, "2026-12-01");
        let other = root.join("other");
        git(&other, None, &["checkout", "-q", "-b", "prog/m/h"]);
        commit(&other, "work.txt", "w", "2026-12-02");
        git(
            &other,
            None,
            &["update-ref", "refs/remotes/origin/prog/m/h", "HEAD"],
        );
        git(
            &other,
            None,
            &["update-ref", "refs/remotes/origin/main", "main"],
        );
        git(&other, None, &["checkout", "-q", "main"]);
        assert!(matches!(standing(&root, "2026-12-05"), Standing::Held(_)));
        let gate = Gate::new(4);
        let programme = Programme::load(&gate, &home.join("docs/programmes/m")).unwrap();
        assert_eq!(
            branch_line(&gate, &programme, "h"),
            "prog/m/h (home: none; other: 1 unmerged commit)"
        );
    }

    #[test]
    fn the_hold_date_is_the_last_hold_line_change_however_it_is_written() {
        let root = world();
        let home = root.join("home");
        let written = [
            ("", "\n## Handoff\n\n  Held: relaunch refused\n"),
            ("\"held_on\" = [\"other:p/t1\"]\n", ""),
        ];
        for (keys, body) in written {
            commit(
                &home,
                "docs/programmes/m/h.md",
                &ticket("open", keys, body),
                "2026-12-01",
            );
            // A later edit that does not touch the hold renews nothing.
            let renamed = ticket("open", &format!("{keys}repos = [\"home\"]\n"), body);
            commit(&home, "docs/programmes/m/h.md", &renamed, "2026-12-15");
            let Standing::Review(hold) = standing(&root, "2026-12-16") else {
                panic!("{keys:?} {body:?}: the hold of 2026-12-01 is past its date")
            };
            assert_eq!(key_of(&hold), "2026-12-08", "{keys:?} {body:?}");
        }
    }

    #[test]
    fn a_due_hold_is_paged_once_per_key_and_again_after_it_leaves() {
        let temp = greenlift_core::test_support::short_temp_dir("hold-review");
        let (state, own) = (temp.join("state"), temp.join("own"));
        let map = Map {
            repo_key: "k1",
            label: "relais/p",
            slug: "p",
        };
        let dues = [due("t", "2026-12-24")];
        note(&state, &own, &map, &dues).unwrap();
        note(&state, &own, &map, &dues).unwrap();
        let seen = events(&state);
        assert_eq!(seen.len(), 1, "{seen:?}");
        assert_eq!(seen[0]["kind"], "hold_review");
        assert_eq!(seen[0]["repo_key"], "k1");
        assert_eq!(seen[0]["programme_label"], "relais/p");
        assert_eq!(seen[0]["review_by"], "2026-12-24");
        // A renewed date is a new review.
        note(&state, &own, &map, &[due("t", "2026-12-31")]).unwrap();
        assert_eq!(events(&state).len(), 2);
        // Out of review: the marker goes, and a return pages again.
        note(&state, &own, &map, &[]).unwrap();
        assert!(!own.join(MARKER).exists());
        note(&state, &own, &map, &[due("t", "2026-12-31")]).unwrap();
        assert_eq!(events(&state).len(), 3);
    }
}
