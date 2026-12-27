use super::*;
use greenlift_core::git::git_command;
use greenlift_core::test_support::short_temp_dir;
use greenlift_programme::programme::waits::{Page, Release, ReleaseCondition, SourceError};
use std::sync::atomic::AtomicUsize;
use std::sync::Barrier;

const WALL: OrderingWall<'static> = OrderingWall {
    wall: Duration::from_secs(10),
    named_root: None,
};

/// A time that moves only when told.
struct Time {
    base: Instant,
    passed: Mutex<Duration>,
}

impl Time {
    fn new() -> Self {
        Self {
            base: Instant::now(),
            passed: Mutex::default(),
        }
    }

    fn now(&self) -> Instant {
        self.base + *locked(&self.passed)
    }

    fn pass(&self, secs: u64) {
        *locked(&self.passed) += Duration::from_secs(secs);
    }
}

fn repos(count: usize) -> Vec<PathBuf> {
    (0..count)
        .map(|n| PathBuf::from(format!("/r/{n:02}")))
        .collect()
}

/// A repository read whose one problem is its name.
fn named(repo: &Path) -> RepoFound {
    let mut found = RepoFound::default();
    found.found.problems.push(repository_name(repo));
    found
}

#[test]
fn two_repositories_are_in_flight_together() {
    let now = Instant::now;
    let both = Barrier::new(2);
    let all = side_by_side(
        &repos(2),
        WALL,
        &RoundClock::new(&now),
        &|| false,
        |repo, _| {
            both.wait();
            (named(repo), RepoRead::Done)
        },
    );
    assert_eq!(all.found.problems, ["00", "01"]);
}

#[test]
fn what_is_found_is_in_path_order_whichever_read_ends_first() {
    let now = Instant::now;
    let ended = AtomicUsize::new(0);
    let all = side_by_side(
        &repos(3),
        WALL,
        &RoundClock::new(&now),
        &|| false,
        |repo, _| {
            let name = repository_name(repo);
            // The last in path order ends first.
            let turn = 2 - name.parse::<usize>().expect("a number");
            let deadline = Instant::now() + Duration::from_secs(30);
            while ended.load(Ordering::SeqCst) < turn {
                assert!(Instant::now() < deadline, "not read side by side");
                std::thread::yield_now();
            }
            let mut into = named(repo);
            into.lines.push(name.clone());
            into.rows.push((
                (true, 0),
                true,
                false,
                0,
                Target {
                    label: name.clone(),
                    slug: name.clone(),
                    dir: repo.to_path_buf(),
                },
            ));
            ended.fetch_add(1, Ordering::SeqCst);
            (into, RepoRead::Cut { what: name })
        },
    );
    let order = ["00", "01", "02"];
    assert_eq!(all.found.problems, order);
    assert_eq!(all.lines, order);
    let rows: Vec<&str> = all.rows.iter().map(|row| row.4.label.as_str()).collect();
    assert_eq!(rows, order);
    let cuts: Vec<&str> = all.found.cut.iter().map(|cut| cut.what.as_str()).collect();
    assert_eq!(cuts, order);
}

#[test]
fn a_spent_wall_counts_every_repository_not_started() {
    let time = Time::new();
    let now = || time.now();
    let eight = Barrier::new(8);
    let all = side_by_side(
        &repos(20),
        WALL,
        &RoundClock::new(&now),
        &|| false,
        |repo, _| {
            if eight.wait().is_leader() {
                time.pass(10);
            }
            eight.wait();
            (named(repo), RepoRead::Done)
        },
    );
    assert_eq!(all.found.problems.len(), 8);
    assert_eq!(all.found.cut, [WALL.never_read(12)]);
}

#[test]
fn a_refresh_longer_than_the_wall_leaves_none_unstarted() {
    let time = Time::new();
    let now = || time.now();
    let clock = RoundClock::new(&now);
    let refreshed = AtomicBool::new(false);
    let all = side_by_side(&repos(20), WALL, &clock, &|| false, |repo, _| {
        if !refreshed.swap(true, Ordering::SeqCst) {
            clock.refreshing(|| {
                time.pass(60);
                assert_eq!(clock.spent(), Duration::ZERO, "one still running");
            });
        }
        (named(repo), RepoRead::Done)
    });
    assert_eq!(all.found.problems.len(), 20);
    assert_eq!(all.found.cut, []);
    assert_eq!(clock.spent(), Duration::ZERO);
}

#[test]
fn a_signal_starts_no_further_repository_and_what_was_read_is_kept() {
    let now = Instant::now;
    let signal = AtomicBool::new(false);
    let eight = Barrier::new(8);
    let all = side_by_side(
        &repos(20),
        WALL,
        &RoundClock::new(&now),
        &|| signal.load(Ordering::SeqCst),
        |repo, _| {
            if eight.wait().is_leader() {
                signal.store(true, Ordering::SeqCst);
            }
            eight.wait();
            (named(repo), RepoRead::Done)
        },
    );
    assert_eq!(all.found.problems.len(), 8);
    assert_eq!(all.found.cut, []);
}

#[test]
fn an_interrupted_read_starts_no_further_repository() {
    let now = Instant::now;
    let eight = Barrier::new(8);
    let started = AtomicUsize::new(0);
    let all = side_by_side(
        &repos(20),
        WALL,
        &RoundClock::new(&now),
        &|| false,
        |repo, _| {
            started.fetch_add(1, Ordering::SeqCst);
            eight.wait();
            (named(repo), RepoRead::Interrupted)
        },
    );
    assert_eq!(started.load(Ordering::SeqCst), 8);
    assert_eq!(all.found.problems.len(), 8);
    assert_eq!(all.found.cut, []);
}

/// Answers that the release asked for is out, and counts the asks.
struct Counted(Arc<AtomicUsize>);

impl ReleaseSource for Counted {
    fn page(&self, _: &ReleaseCondition, _: u32, _: Duration) -> Result<Page, SourceError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(Page {
            releases: vec![Release {
                tag: "v2.0".to_string(),
                draft: false,
                prerelease: false,
            }],
            last: true,
        })
    }
}

fn git(dir: &Path, args: &[&str]) {
    let out = git_command(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// `<root>/<name>` with one approved map whose ticket waits on a release,
/// published to an origin beside the root.
fn waiting_repository(root: &Path, origins: &Path, name: &str) {
    let repo = root.join(name);
    let map = repo.join("docs/programmes/p");
    std::fs::create_dir_all(&map).expect("map dir");
    std::fs::write(
        map.join("map.md"),
        "+++\nstatus = \"approved\"\napproved = \"2026-12-06\"\n+++\n# Demo\n\n## Destination\n\n\
         Ship it.\n\n## Notes\n\nNone.\n\n## Decisions so far\n\nNone.\n\n## Not yet specified\n\n\
         None.\n\n## Out of scope\n\nNone.\n",
    )
    .expect("map");
    std::fs::write(
        map.join("t1.md"),
        "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"open\"\nblocked_by = []\n\
         waits_on = [\"github-release:o/r>=2.0\"]\n+++\n# One\n\n## Question\n\nWhich?\n",
    )
    .expect("ticket");
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let origin = origins.join(format!("{name}.git"));
    let origin = origin.to_str().expect("utf8");
    git(&repo, &["clone", "-q", "--bare", ".", origin]);
    git(&repo, &["remote", "add", "origin", origin]);
    git(&repo, &["fetch", "-q", "origin"]);
    git(&repo, &["remote", "set-head", "origin", "main"]);
}

#[test]
fn two_maps_waiting_on_one_release_ask_it_once() {
    let scratch = short_temp_dir("order-waits");
    let root = scratch.join("root");
    let origins = scratch.join("origins");
    std::fs::create_dir_all(&origins).expect("origins");
    waiting_repository(&root, &origins, "alpha");
    waiting_repository(&root, &origins, "beta");
    let asked = Arc::new(AtomicUsize::new(0));
    let mut source = Counted(Arc::clone(&asked));
    let found = eligible(
        &Gate::new(4),
        &root,
        &scratch.join("state"),
        Some(&mut source),
        OrderingWall {
            wall: Duration::from_secs(300),
            named_root: None,
        },
    )
    .expect("ordered");
    assert_eq!(found.problems, Vec::<String>::new());
    assert_eq!(found.targets.len(), 2);
    assert_eq!(found.ready_repos.len(), 2, "both see the release");
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}
