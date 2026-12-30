use crate::programme::par::PARALLEL;
use std::path::{Path, PathBuf};

use greenlift_core::disk::{DiskProbe, Volume};

use super::clone::{clone_back, origin_head, recover, CloneError};
use super::*;
use crate::programme::reap::Real;

const NOW: i64 = 1_800_000_000;

pub(crate) fn sh(dir: &Path, args: &[&str]) -> String {
    let out = greenlift_core::git::git_command(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(["-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(args)
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[derive(Debug)]
struct Disk(u64);

impl DiskProbe for Disk {
    fn volume_of(&self, _path: &Path) -> Option<Volume> {
        Some(Volume {
            id: 1,
            mount: "/".into(),
            available: self.0,
        })
    }
}

const ROOMY: (&dyn DiskProbe, u64) = (&Disk(u64::MAX), 0);

struct World {
    _temp: greenlift_core::test_support::TempDir,
    root: PathBuf,
    repos: Repos,
    origin: PathBuf,
}

/// An origin with one commit, and its checkout `alpha` under the root.
fn world() -> World {
    let temp = greenlift_core::test_support::short_temp_dir("repos");
    let base = crate::programme::reap::canonical(&temp);
    let root = base.join("root");
    std::fs::create_dir(&root).expect("root");
    let origin = base.join("alpha.git");
    sh(
        &base,
        &[
            "init",
            "-q",
            "--bare",
            "-b",
            "main",
            &origin.to_string_lossy(),
        ],
    );
    sh(&root, &["clone", "-q", &origin.to_string_lossy(), "alpha"]);
    let alpha = root.join("alpha");
    sh(&alpha, &["checkout", "-q", "-B", "main"]);
    std::fs::write(alpha.join("a.txt"), "a").expect("write");
    sh(&alpha, &["add", "a.txt"]);
    sh(&alpha, &["commit", "-q", "-m", "one"]);
    sh(&alpha, &["push", "-q", "-u", "origin", "main"]);
    World {
        repos: Repos::in_state_dir(&base.join("state")),
        _temp: temp,
        root,
        origin,
    }
}

impl World {
    fn alpha(&self) -> PathBuf {
        self.root.join("alpha")
    }

    /// Lists alpha, then takes it away as a removal does.
    fn remove(&self, removed: Removed) {
        let alpha = self.alpha();
        assert_eq!(
            self.repos
                .refresh(
                    &|path| origin_of(&Real, path),
                    std::slice::from_ref(&alpha),
                    PARALLEL
                )
                .expect("refresh"),
            Listing::Written
        );
        self.repos
            .update(|repos| repos.get_mut(&alpha).expect("listed").removed = Some(removed))
            .expect("update");
        std::fs::remove_dir_all(&alpha).expect("remove");
    }

    fn absent(&self) -> Absent {
        self.repos
            .absent(&self.root)
            .expect("read")
            .pop()
            .expect("one absent")
    }

    fn clone_with(&self, disk: (&dyn DiskProbe, u64)) -> Result<(), CloneError> {
        let absent = self.absent();
        let held = self
            .repos
            .hold(&absent.path)
            .expect("lock")
            .expect("nobody holds it");
        clone_back(&self.repos, &held, &absent, disk)
    }
}

#[test]
fn a_checkout_is_listed_with_its_origin() {
    let world = world();
    assert_eq!(
        world
            .repos
            .refresh(&|path| origin_of(&Real, path), &[world.alpha()], PARALLEL)
            .expect("refresh"),
        Listing::Written
    );
    let listed = world.repos.read().expect("read");
    assert_eq!(
        listed.get(&world.alpha()),
        Some(&Entry {
            origin: world.origin.to_string_lossy().into_owned(),
            removed: None,
            failure: None,
        })
    );
    assert_eq!(world.repos.absent(&world.root).expect("read"), []);
}

#[test]
fn a_changed_origin_is_listed_again() {
    let world = world();
    let alpha = world.alpha();
    assert_eq!(
        world
            .repos
            .refresh(
                &|path| origin_of(&Real, path),
                std::slice::from_ref(&alpha),
                PARALLEL
            )
            .expect("refresh"),
        Listing::Written
    );
    sh(&alpha, &["remote", "set-url", "origin", "/elsewhere.git"]);
    // Older than the list: a known checkout is read again all the same.
    std::fs::File::options()
        .append(true)
        .open(alpha.join(".git/config"))
        .and_then(|file| {
            file.set_modified(std::time::SystemTime::now() - Duration::from_secs(3600))
        })
        .expect("touch");
    assert_eq!(
        world
            .repos
            .refresh(
                &|path| origin_of(&Real, path),
                std::slice::from_ref(&alpha),
                PARALLEL
            )
            .expect("refresh"),
        Listing::Written
    );
    assert_eq!(
        world.repos.read().expect("read")[&alpha].origin,
        "/elsewhere.git"
    );
}

#[test]
fn a_checkout_left_unread_keeps_its_entry() {
    let world = world();
    let alpha = world.alpha();
    assert_eq!(
        world
            .repos
            .refresh(
                &|path| origin_of(&Real, path),
                std::slice::from_ref(&alpha),
                PARALLEL
            )
            .expect("refresh"),
        Listing::Written
    );
    let before = world.repos.read().expect("read")[&alpha].origin.clone();
    assert_eq!(
        world
            .repos
            .refresh(&|_| None, std::slice::from_ref(&alpha), PARALLEL)
            .expect("refresh"),
        Listing::Written
    );
    assert_eq!(world.repos.read().expect("read")[&alpha].origin, before);
}

#[test]
fn a_symlink_to_a_checkout_is_not_listed() {
    let world = world();
    let link = world.root.join("alias");
    std::os::unix::fs::symlink(world.alpha(), &link).expect("symlink");
    assert_eq!(
        world
            .repos
            .refresh(&|path| origin_of(&Real, path), &[link], PARALLEL)
            .expect("refresh"),
        Listing::Written
    );
    assert!(world.repos.read().expect("read").is_empty());
}

#[test]
fn a_list_that_is_not_understood_is_never_overwritten() {
    let world = world();
    std::fs::create_dir_all(&world.repos.dir).expect("dir");
    for text in ["not json", r#"{"version": 99, "repos": {}}"#] {
        std::fs::write(world.repos.file(), text).expect("write");
        assert!(world.repos.read().is_err());
        assert!(world
            .repos
            .refresh(&|path| origin_of(&Real, path), &[world.alpha()], PARALLEL)
            .is_err());
        assert!(world.repos.update(|repos| repos.clear()).is_err());
        assert_eq!(
            std::fs::read_to_string(world.repos.file()).expect("read"),
            text
        );
    }
}

#[test]
fn a_removed_checkout_comes_back_with_its_config_and_its_run_refs() {
    let world = world();
    let alpha = world.alpha();
    // A candidate origin has never seen.
    sh(&alpha, &["checkout", "-q", "--detach"]);
    std::fs::write(alpha.join("b.txt"), "candidate").expect("write");
    sh(&alpha, &["add", "b.txt"]);
    sh(&alpha, &["commit", "-q", "-m", "candidate"]);
    let candidate = sh(&alpha, &["rev-parse", "HEAD"]);
    sh(
        &alpha,
        &["update-ref", "refs/greenlift/runs/r1", &candidate],
    );
    std::fs::create_dir_all(world.repos.bundles()).expect("dir");
    let bundle = world.repos.bundles().join("alpha.bundle");
    sh(
        &alpha,
        &[
            "bundle",
            "create",
            "-q",
            &bundle.to_string_lossy(),
            "refs/greenlift/runs/r1",
        ],
    );
    let tasks = world.repos.bundles().join("alpha.greenlift");
    std::fs::create_dir_all(tasks.join("tasks")).expect("dir");
    std::fs::write(tasks.join("tasks/1.json"), "{}").expect("write");
    world.remove(Removed {
        at: NOW,
        config: vec![
            ("greengate.mode".into(), "rnd".into()),
            ("greengate.skip".into(), "a".into()),
            ("greengate.skip".into(), "b c".into()),
        ],
        bundle: Some(bundle.clone()),
        tasks: Some(tasks.clone()),
        ..Removed::default()
    });
    assert_eq!(world.absent().name, "alpha");

    world.clone_with(ROOMY).expect("clones");

    assert_eq!(
        std::fs::read_to_string(alpha.join("a.txt")).expect("read"),
        "a"
    );
    assert_eq!(
        sh(&alpha, &["show", "refs/greenlift/runs/r1:b.txt"]),
        "candidate"
    );
    assert_eq!(sh(&alpha, &["config", "greengate.mode"]), "rnd");
    assert_eq!(
        sh(&alpha, &["config", "--get-all", "greengate.skip"]),
        "a\nb c"
    );
    assert!(alpha.join(".greenlift/tasks/1.json").exists());
    assert!(!bundle.exists() && !tasks.exists());
    assert_eq!(world.repos.absent(&world.root).expect("read"), []);
    assert!(!beside(&alpha, CLONING).exists());
}

/// A checkout removed before the rename saved relais's run refs: the clone
/// brings them back under greenlift's prefix, where greenlift looks.
#[test]
fn a_bundle_saved_before_the_rename_comes_back_under_greenlift_refs() {
    let world = world();
    let alpha = world.alpha();
    sh(&alpha, &["checkout", "-q", "--detach"]);
    std::fs::write(alpha.join("b.txt"), "candidate").expect("write");
    sh(&alpha, &["add", "b.txt"]);
    sh(&alpha, &["commit", "-q", "-m", "candidate"]);
    let candidate = sh(&alpha, &["rev-parse", "HEAD"]);
    sh(
        &alpha,
        &["update-ref", "refs/relais/candidates/r1/final", &candidate],
    );
    std::fs::create_dir_all(world.repos.bundles()).expect("dir");
    let bundle = world.repos.bundles().join("alpha.bundle");
    sh(
        &alpha,
        &[
            "bundle",
            "create",
            "-q",
            &bundle.to_string_lossy(),
            "refs/relais/candidates/r1/final",
        ],
    );
    world.remove(Removed {
        at: NOW,
        bundle: Some(bundle.clone()),
        ..Removed::default()
    });

    world.clone_with(ROOMY).expect("clones");

    assert_eq!(
        sh(
            &alpha,
            &["show", "refs/greenlift/candidates/r1/final:b.txt"]
        ),
        "candidate"
    );
    assert_eq!(sh(&alpha, &["for-each-ref", "refs/relais"]), "");
}

#[test]
fn a_bundle_that_cannot_be_read_fails_the_clone() {
    let world = world();
    let bundle = world.root.join("broken.bundle");
    std::fs::write(&bundle, "no bundle").expect("write");
    world.remove(Removed {
        bundle: Some(bundle.clone()),
        ..Removed::default()
    });
    assert!(matches!(world.clone_with(ROOMY), Err(CloneError::Git(_))));
    assert!(!world.alpha().exists());
    assert!(bundle.exists());
}

#[test]
fn a_dead_origin_fails_the_clone_and_leaves_nothing() {
    let world = world();
    world.remove(Removed::default());
    std::fs::remove_dir_all(&world.origin).expect("remove");
    let error = world.clone_with(ROOMY).expect_err("fails");
    assert!(error.counts());
    assert!(matches!(error, CloneError::Git(_)), "{error}");
    assert!(!world.alpha().exists());
    assert!(!beside(&world.alpha(), CLONING).exists());
    assert_eq!(world.absent().name, "alpha");
}

#[test]
fn a_clone_that_would_cross_the_floor_does_not_start() {
    let world = world();
    world.remove(Removed {
        bytes: Some(3 << 30),
        ..Removed::default()
    });
    let error = world
        .clone_with((&Disk(22 << 30), 20 << 30))
        .expect_err("no room");
    assert!(error.counts());
    assert_eq!(
        error.to_string(),
        format!(
            "22.0 GiB free, and it needs 3.0 GiB above the 20.0 GiB floor; make room: \
             GREENLIFT_DISK_FLOOR_GIB=23 greenlift programme reclaim --yes --root {}",
            crate::programme::merge_driver::shell_quote(&world.root.to_string_lossy())
        )
    );
    world
        .clone_with((&Disk(23 << 30), 20 << 30))
        .expect("exactly enough");
}

#[test]
fn a_taken_path_is_not_cloned_over() {
    let world = world();
    world.remove(Removed::default());
    let absent = world.absent();
    std::fs::write(world.alpha(), "mine").expect("write");
    let held = world
        .repos
        .hold(&absent.path)
        .expect("lock")
        .expect("nobody holds it");
    let error = clone_back(&world.repos, &held, &absent, ROOMY).expect_err("taken");
    assert!(matches!(error, CloneError::Occupied(_)), "{error}");
    assert_eq!(
        std::fs::read_to_string(world.alpha()).expect("read"),
        "mine"
    );
}

#[test]
fn a_second_clone_on_the_machine_waits_without_a_failure() {
    let world = world();
    world.remove(Removed::default());
    let _running = world.repos.hold_clones().expect("lock").expect("free");
    let error = world.clone_with(ROOMY).expect_err("busy");
    assert!(matches!(error, CloneError::Busy));
    assert!(!error.counts());
}

#[test]
fn what_a_killed_clone_left_does_not_stop_the_next() {
    let world = world();
    world.remove(Removed::default());
    let leftover = beside(&world.alpha(), CLONING);
    std::fs::create_dir_all(leftover.join(".git")).expect("dir");
    std::fs::create_dir_all(beside(&world.alpha(), REMOVING).join("rest")).expect("dir");
    assert_eq!(
        crate::programme::load::repositories(&world.root).expect("list"),
        Vec::<PathBuf>::new()
    );
    world.clone_with(ROOMY).expect("clones");
    assert!(world.alpha().join("a.txt").exists());
    assert!(!leftover.exists());
    assert!(!beside(&world.alpha(), REMOVING).exists());
}

#[test]
fn a_removal_killed_before_the_record_is_undone() {
    let world = world();
    let alpha = world.alpha();
    assert_eq!(
        world
            .repos
            .refresh(
                &|path| origin_of(&Real, path),
                std::slice::from_ref(&alpha),
                PARALLEL
            )
            .expect("refresh"),
        Listing::Written
    );
    std::fs::rename(&alpha, beside(&alpha, REMOVING)).expect("rename");
    {
        let _at_work = world.repos.hold(&alpha).expect("lock").expect("free");
        assert_eq!(recover(&world.repos, &world.root), Vec::<String>::new());
    }
    let lines = recover(&world.repos, &world.root);
    assert_eq!(lines.len(), 1);
    assert!(lines[0].starts_with("put back "), "{lines:?}");
    assert!(alpha.join("a.txt").exists());
}

#[test]
fn a_removal_killed_after_the_record_is_finished() {
    let world = world();
    let alpha = world.alpha();
    world.remove(Removed::default());
    std::fs::create_dir_all(beside(&alpha, REMOVING).join("rest")).expect("dir");
    let lines = recover(&world.repos, &world.root);
    assert!(lines[0].starts_with("finished "), "{lines:?}");
    assert!(!beside(&alpha, REMOVING).exists());
    assert!(!alpha.exists());
}

#[test]
fn a_deletion_that_cannot_finish_neither_blocks_the_clone_nor_comes_back() {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = |path: &Path, bits| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(bits)).expect("mode");
    };
    let world = world();
    let alpha = world.alpha();
    world.remove(Removed::default());
    let locked = beside(&alpha, REMOVING).join("locked");
    std::fs::create_dir_all(locked.join("rest")).expect("dir");
    mode(&locked, 0o500);
    world.clone_with(ROOMY).expect("clones");
    assert!(
        !beside(&alpha, REMOVING).exists(),
        "the next removal is free"
    );
    std::fs::remove_dir_all(&alpha).expect("remove");
    let lines = recover(&world.repos, &world.root);
    assert!(
        lines[0].starts_with("the rest of a removal stays"),
        "{lines:?}"
    );
    assert!(!alpha.exists(), "half a checkout is never put back");
    let leftover = beside(&alpha, &format!("{LEFTOVER}0-"));
    mode(&leftover.join("locked"), 0o700);
    recover(&world.repos, &world.root);
    assert!(!leftover.exists());
}

#[test]
fn a_repair_that_cannot_delete_frees_the_name_of_the_next_removal() {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = |path: &Path, bits| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(bits)).expect("mode");
    };
    let world = world();
    let alpha = world.alpha();
    world.remove(Removed::default());
    let locked = beside(&alpha, REMOVING).join("locked");
    std::fs::create_dir_all(locked.join("rest")).expect("dir");
    mode(&locked, 0o500);
    let lines = recover(&world.repos, &world.root);
    assert!(lines[0].starts_with("could not repair "), "{lines:?}");
    assert!(!beside(&alpha, REMOVING).exists());
    let leftover = beside(&alpha, &format!("{LEFTOVER}0-"));
    mode(&leftover.join("locked"), 0o700);
    recover(&world.repos, &world.root);
    assert!(!leftover.exists());
}

#[test]
fn an_undone_removal_never_replaces_what_is_at_its_path() {
    let world = world();
    let leftover = beside(&world.alpha(), REMOVING);
    std::fs::create_dir_all(&leftover).expect("dir");
    let lines = recover(&world.repos, &world.root);
    assert!(lines[0].starts_with("could not repair "), "{lines:?}");
    assert!(leftover.exists());
    assert!(world.alpha().join("a.txt").exists());
}

#[test]
fn a_removal_recorded_during_a_refresh_stands() {
    let world = world();
    world.remove(Removed {
        at: NOW,
        ..Removed::default()
    });
    assert_eq!(
        world
            .repos
            .refresh(&|path| origin_of(&Real, path), &[world.alpha()], PARALLEL)
            .expect("refresh"),
        Listing::Written
    );
    assert_eq!(world.absent().removed.at, NOW);
}

#[test]
fn a_failing_clone_waits_longer_each_time_and_pages_once() {
    let world = world();
    world.remove(Removed::default());
    let path = world.alpha();
    assert_eq!(
        world
            .repos
            .failed(&path, (Tried::Clone, "down"), NOW)
            .expect("write"),
        None
    );
    let wait = |failure: &Failure| failure.retry_at() - failure.last;
    let failure = || world.absent().failure.expect("a failure");
    assert_eq!(wait(&failure()), 600);
    assert!(failure().waits(NOW + 599));
    assert!(!failure().waits(NOW + 600));
    let later = NOW + 600;
    assert_eq!(
        world
            .repos
            .failed(&path, (Tried::Clone, "down"), later)
            .expect("write"),
        None
    );
    assert_eq!(wait(&failure()), 1200);
    let hour = NOW + 3600;
    let paged = world
        .repos
        .failed(&path, (Tried::Clone, "still down"), hour)
        .expect("write");
    assert_eq!(paged.map(|failure| failure.why), Some("still down".into()));
    let again = world.repos.failed(&path, (Tried::Clone, "down"), hour);
    assert!(again.expect("write").is_some(), "its page was not written");
    world.repos.paged(&path).expect("write");
    assert_eq!(
        world
            .repos
            .failed(&path, (Tried::Clone, "down"), hour + 1)
            .expect("write"),
        None
    );
    for _ in 0..40 {
        world
            .repos
            .failed(&path, (Tried::Clone, "down"), hour)
            .expect("write");
    }
    assert_eq!(wait(&failure()), 6 * 3600);
}

#[test]
fn a_day_that_came_wakes_a_removed_repository() {
    let day = |text: &str| text.parse::<NaiveDate>().expect("a day");
    let removed = Removed {
        wake: Some(day("2026-12-24")),
        ..Removed::default()
    };
    assert!(!removed.wakes(day("2026-12-23")));
    assert!(removed.wakes(day("2026-12-24")));
    assert!(!Removed::default().wakes(day("2026-12-24")));
}

#[test]
fn origin_names_its_head() {
    let world = world();
    let origin = world.origin.to_string_lossy();
    assert_eq!(
        origin_head(&origin, &world.root),
        Ok(sh(&world.alpha(), &["rev-parse", "HEAD"]))
    );
    assert!(origin_head("/nowhere.git", &world.root).is_err());
}

/// A checkout cloned again by hand, without what the removal saved.
fn cloned_by_hand(origin_of_clone: impl Fn(&World) -> PathBuf) -> (World, PathBuf) {
    let world = world();
    let tasks = world.repos.bundles().join("alpha.greenlift");
    std::fs::create_dir_all(tasks.join("tasks")).expect("dir");
    std::fs::write(tasks.join("tasks/1.json"), "{}").expect("write");
    world.remove(Removed {
        config: vec![("greengate.mode".into(), "rnd".into())],
        tasks: Some(tasks.clone()),
        ..Removed::default()
    });
    let origin = origin_of_clone(&world);
    sh(
        &world.root,
        &["clone", "-q", &origin.to_string_lossy(), "alpha"],
    );
    (world, tasks)
}

#[test]
fn a_checkout_cloned_by_hand_gets_what_was_saved_of_it() {
    let (world, tasks) = cloned_by_hand(|world| world.origin.clone());
    let alpha = world.alpha();
    // The refresh alone never forgets where the copies are.
    assert_eq!(
        world
            .repos
            .refresh(
                &|path| origin_of(&Real, path),
                std::slice::from_ref(&alpha),
                PARALLEL
            )
            .expect("refresh"),
        Listing::Written
    );
    let lines = recover(&world.repos, &world.root);
    assert!(
        lines[0].contains("is back, with what was saved"),
        "{lines:?}"
    );
    assert_eq!(sh(&alpha, &["config", "greengate.mode"]), "rnd");
    assert!(alpha.join(".greenlift/tasks/1.json").exists() && !tasks.exists());
    assert_eq!(world.repos.read().expect("read")[&alpha].removed, None);
    assert_eq!(recover(&world.repos, &world.root), Vec::<String>::new());
}

#[test]
fn an_origin_that_cannot_be_read_forgets_nothing() {
    let (world, tasks) = cloned_by_hand(|world| world.origin.clone());
    let alpha = world.alpha();
    let origin = world.origin.to_string_lossy();
    sh(&alpha, &["remote", "remove", "origin"]);
    let lines = recover(&world.repos, &world.root);
    assert!(
        lines[0].contains("its origin could not be read")
            && lines[0].contains(&format!("remote add origin {origin}")),
        "{lines:?}"
    );
    let entries = world.repos.read().expect("read");
    let removed = entries[&alpha].removed.as_ref().expect("still recorded");
    assert_eq!(removed.config.len(), 1);
    assert!(tasks.exists());
    sh(&alpha, &["remote", "add", "origin", &origin]);
    recover(&world.repos, &world.root);
    assert_eq!(sh(&alpha, &["config", "greengate.mode"]), "rnd");
}

#[test]
fn a_clone_by_hand_still_at_work_gets_nothing_yet() {
    let (world, tasks) = cloned_by_hand(|world| world.origin.clone());
    let alpha = world.alpha();
    let lock = alpha.join(".git/index.lock");
    std::fs::write(&lock, "").expect("write");
    let lines = recover(&world.repos, &world.root);
    assert!(lines[0].contains("git is at work there"), "{lines:?}");
    assert!(tasks.exists());
    assert!(world.repos.read().expect("read")[&alpha].removed.is_some());
    std::fs::remove_file(&lock).expect("remove");
    assert_eq!(recover(&world.repos, &world.root).len(), 1);
    assert!(!tasks.exists());
}

#[test]
fn a_config_that_cannot_be_read_gets_nothing_added() {
    let (world, tasks) = cloned_by_hand(|world| world.origin.clone());
    let alpha = world.alpha();
    let entry = world.repos.read().expect("read").remove(&alpha);
    let removed = entry.and_then(|entry| entry.removed).expect("removed");
    std::fs::write(alpha.join(".git/config"), "[broken").expect("write");
    let put = super::clone::put_back(&alpha, &removed);
    assert!(put.is_err_and(|error| error.to_string().contains("git config")));
    let config = std::fs::read_to_string(alpha.join(".git/config")).expect("read");
    assert_eq!(config, "[broken");
    assert!(tasks.exists());
}

#[test]
fn what_the_person_set_since_stays() {
    let (world, _) = cloned_by_hand(|world| world.origin.clone());
    let alpha = world.alpha();
    sh(&alpha, &["config", "greengate.mode", "prod"]);
    recover(&world.repos, &world.root);
    assert_eq!(
        sh(&alpha, &["config", "--get-all", "greengate.mode"]),
        "prod"
    );
}

#[test]
fn a_question_that_fails_after_a_clone_did_leaves_it_a_failed_clone() {
    let world = world();
    world.remove(Removed::default());
    let alpha = world.alpha();
    for tried in [Tried::Clone, Tried::Question] {
        world
            .repos
            .failed(&alpha, (tried, "down"), 0)
            .expect("recorded");
    }
    let entries = world.repos.read().expect("read");
    let failure = entries[&alpha].failure.as_ref().expect("a failure");
    assert_eq!((failure.tried, failure.count), (Tried::Clone, 2));
}

#[test]
fn another_repository_at_its_path_gets_none_of_it() {
    let (world, tasks) = cloned_by_hand(|world| {
        let other = world.root.parent().expect("base").join("other.git");
        let origin = world.origin.to_string_lossy();
        sh(
            &world.root,
            &["clone", "-q", "--bare", &origin, &other.to_string_lossy()],
        );
        other
    });
    let lines = recover(&world.repos, &world.root);
    assert!(lines[0].contains("is another repository now"), "{lines:?}");
    assert!(tasks.exists() && !world.alpha().join(".greenlift").exists());
}

#[test]
fn a_list_with_a_day_that_is_none_is_not_trusted() {
    let world = world();
    world.remove(Removed::default());
    let file = world.repos.file();
    let text = std::fs::read_to_string(&file).expect("read");
    std::fs::write(&file, text.replace("\"wake\": null", "\"wake\": \"soon\"")).expect("write");
    assert!(world.repos.read().is_err());
}
