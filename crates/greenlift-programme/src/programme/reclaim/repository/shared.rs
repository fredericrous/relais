//! What every checkout's gates read of the machine: links, open files, live
//! sessions and maps. Read once per pass, before the first gate; the open
//! files, claims and launches again after a rename.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use chrono::NaiveDate;

use super::{listing, ByPath, Checkouts, Names, Stay, PROBE_WALL};
use crate::programme::analysis::Standing;
use crate::programme::claim;
use crate::programme::drive::{self, RunState};
use crate::programme::gitgate::Gate;
use crate::programme::launch::record;
use crate::programme::load::{self, Found, Programme};
use crate::programme::model::{MapStatus, Status, Ticket, Until};
use crate::programme::par::par_map;
use crate::programme::pause;
use crate::programme::reap::{canonical, Runner};
use crate::programme::waits as release_waits;

/// The programmes one checkout holds, for the entry of its removal.
#[derive(Debug, Default)]
pub(super) struct Programmes {
    pub(super) slugs: Vec<String>,
    /// One of them is approved or standing.
    pub(super) driven: bool,
    /// The next day a ticket comes due or a pause ends.
    pub(super) wake: Option<NaiveDate>,
}

impl Programmes {
    fn wake_on(&mut self, day: NaiveDate) {
        self.wake = Some(self.wake.map_or(day, |known| known.min(day)));
    }
}

/// What one pass read of the machine.
pub(super) struct Shared {
    links: Result<Vec<PathBuf>, String>,
    open: Result<Vec<(u32, PathBuf)>, String>,
    pub(super) maps: Maps,
    /// Why a checkout must stay for a session at work.
    live: ByPath<Stay>,
    /// A failure that leaves every checkout unjudged.
    failed: Option<String>,
}

/// What the maps say, of one checkout or of all.
#[derive(Default)]
pub(super) struct Maps {
    pub(super) programmes: ByPath<Programmes>,
    /// Why a checkout must stay for what a map waits on.
    watched: ByPath<Stay>,
    /// Which checkouts a ticket names, by repository key, slug and ticket.
    named: BTreeMap<(String, String, String), Vec<PathBuf>>,
}

/// Where the maps are read and when: what the reading threads share.
struct Place<'a> {
    git_gate: &'a Gate,
    root: &'a Path,
    state_dir: &'a Path,
    now: i64,
}

/// The directories whose symlinks put a checkout in use: those of `PATH`,
/// the global `node_modules` beside each, and the person's configuration.
pub fn link_dirs(home: &Path, path: Option<&OsStr>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for bin in path.map(std::env::split_paths).into_iter().flatten() {
        if let Some(prefix) = bin.parent() {
            dirs.push(prefix.join("lib/node_modules"));
        }
        dirs.push(bin);
    }
    for rel in [
        ".config",
        ".config/git",
        ".local/lib/node_modules",
        ".claude",
        ".claude/agents",
        ".claude/commands",
        ".claude/hooks",
        ".claude/skills",
        "Library/LaunchAgents",
    ] {
        dirs.push(home.join(rel));
    }
    dirs.sort();
    dirs.dedup();
    dirs
}

/// Where the symlinks of `dirs` and of the root lead, a scoped package's
/// one level down included.
fn link_targets(dirs: &[PathBuf], root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut targets = Vec::new();
    let mut left: Vec<PathBuf> = dirs.to_vec();
    left.push(root.to_path_buf());
    while let Some(dir) = left.pop() {
        // A `PATH` directory can itself be in a checkout.
        if dir != root {
            targets.push(canonical(&dir));
        }
        let entries = match listing(&dir) {
            Ok(entries) => entries,
            // `PATH` names files and directories of other users too.
            Err(_) if dir != root => continue,
            Err(why) => return Err(why),
        };
        for path in entries {
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue; // gone since it was listed
            };
            if meta.file_type().is_symlink() {
                targets.push(canonical(&path));
            } else if meta.is_dir()
                && path
                    .file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with('@'))
            {
                left.push(path);
            }
        }
    }
    Ok(targets)
}

/// The object stores the checkout at `path` borrows from (`git clone
/// --shared` or `--reference`): it breaks when one goes.
fn lenders(path: &Path) -> Result<Vec<PathBuf>, String> {
    let objects = path.join(".git/objects");
    let file = objects.join("info/alternates");
    match std::fs::read_to_string(&file) {
        Ok(stores) => Ok(stores
            .lines()
            .map(|store| canonical(&objects.join(store)))
            .collect()),
        // As for nearly every checkout.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(format!("{}: {error}", file.display())),
    }
}

/// Every open file and working directory of the person's processes, git's
/// own file watchers left out: they end with the directory they watch.
pub(super) fn open_files(runner: &dyn Runner, cwd: &Path) -> Result<Vec<(u32, PathBuf)>, String> {
    let asked = |program: &str, args: &[&str]| -> Result<String, String> {
        let out = runner
            .run(program, args, cwd, PROBE_WALL)
            .map_err(|why| format!("{program}: {why}"))?;
        if out.code != 0 || out.stdout.is_empty() {
            return Err(format!("{program} exit {}", out.code));
        }
        Ok(out.stdout)
    };
    let user = asked("id", &["-u"])?;
    let processes = asked("ps", &["-axo", "pid=,command="])?;
    let watchers: BTreeSet<u32> = processes
        .lines()
        .filter(|line| line.contains("fsmonitor--daemon"))
        .filter_map(|line| line.split_whitespace().next()?.parse().ok())
        .collect();
    let table = asked("lsof", &["-nPw", "-Fpn", "-u", user.trim()])?;
    let mut found = Vec::new();
    let mut pid = None;
    for line in table.lines() {
        if let Some(text) = line.strip_prefix('p') {
            pid = text
                .parse::<u32>()
                .ok()
                .filter(|pid| !watchers.contains(pid));
        } else if let (Some(path), Some(pid)) = (line.strip_prefix('n'), pid) {
            if path.starts_with('/') {
                found.push((pid, PathBuf::from(path)));
            }
        }
    }
    Ok(found)
}

pub(super) fn not_open(open: &[(u32, PathBuf)], path: &Path) -> Result<(), Stay> {
    match open.iter().find(|(_, file)| file.starts_with(path)) {
        Some((pid, _)) => Err(Stay::Kept(format!("pid {pid} is using it"))),
        None => Ok(()),
    }
}

impl Shared {
    pub(super) fn read(on: &Checkouts<'_>) -> Self {
        let mut shared = Self {
            links: link_targets(&on.link_dirs, &on.root),
            open: open_files(on.runner, &on.root),
            maps: Maps::default(),
            live: BTreeMap::new(),
            failed: None,
        };
        match on.paths() {
            Ok(paths) => {
                shared.links = shared.links.and_then(|mut links| {
                    for path in &paths {
                        links.extend(lenders(path)?);
                    }
                    Ok(links)
                });
                let place = Place {
                    git_gate: on.git_gate,
                    root: &on.root,
                    state_dir: &on.state_dir,
                    now: on.now(),
                };
                for maps in par_map(&paths, |path| Maps::read(&place, path)) {
                    shared.maps.join(maps);
                }
                for path in &paths {
                    if let Err(stay) = live_work_of(on, path, &shared.maps.named) {
                        for (holder, stay) in stay {
                            shared.live.entry(holder).or_insert(stay);
                        }
                    }
                }
            }
            Err(why) => shared.failed = Some(why),
        }
        shared
    }
}

impl Maps {
    /// Reads the maps of the checkout at `path`. One that cannot be read
    /// keeps its own checkout and no other.
    fn read(on: &Place<'_>, path: &Path) -> Self {
        let mut maps = Self::default();
        maps.add(on, path);
        maps
    }

    /// Adds what the maps of another checkout say; the first reason stays.
    fn join(&mut self, other: Self) {
        self.programmes.extend(other.programmes);
        self.named.extend(other.named);
        for (path, stay) in other.watched {
            self.watch(&path, stay);
        }
    }

    fn add(&mut self, on: &Place<'_>, path: &Path) {
        let unread = |why: String| Stay::Unknown(format!("its maps: {why}"));
        let listed = match load::programmes_of(on.git_gate, path) {
            Ok(listed) => listed,
            Err(error) => {
                self.watch(path, unread(error.to_string()));
                return;
            }
        };
        if let Some(dir) = listed.unreadable.first().or(listed.out_of_files.first()) {
            self.watch(path, unread(format!("{} not read", dir.display())));
        }
        self.programmes.entry(path.to_path_buf()).or_default().slugs = listed
            .found
            .iter()
            .map(|found| found.slug.clone())
            .collect();
        for found in &listed.found {
            if let Err(why) = self.read_map(on, path, found) {
                self.watch(path, unread(format!("{}: {why}", found.slug)));
            }
        }
    }

    fn watch(&mut self, path: &Path, stay: Stay) {
        self.watched.entry(path.to_path_buf()).or_insert(stay);
    }

    fn read_map(&mut self, on: &Place<'_>, path: &Path, found: &Found) -> Result<(), String> {
        let map = found.load(on.git_gate).map_err(|error| error.to_string())?;
        let driven = matches!(
            map.map.status(),
            Some(MapStatus::Approved | MapStatus::Standing)
        );
        let today = day_of(on.now);
        let slug = &found.slug;
        let own = self.programmes.entry(path.to_path_buf()).or_default();
        own.driven |= driven;
        let mut holds: Vec<(PathBuf, String)> = Vec::new();
        match map.map.pause.as_ref().map(|pause| &pause.until) {
            Some(Until::Date(day)) if driven && *day > today => own.wake_on(*day),
            Some(Until::Ticket(ticket)) => {
                let holding = map.paused(on.git_gate, today).is_some();
                if holding {
                    let label = format!("the pause of {slug} waits on it");
                    match pause::repository_named(on.git_gate, on.root, &ticket.repo) {
                        Ok(dir) => holds.push((on.root.join(dir), label.clone())),
                        // The pause fails closed on that name as well.
                        Err(why) => return Err(why),
                    }
                    if driven {
                        holds.push((path.to_path_buf(), format!("{slug} waits on a ticket")));
                    }
                }
            }
            Some(Until::Date(_)) | None => {}
        }
        holds.extend(self.ticket_holds(on, path, &map, (driven, today))?);
        if driven {
            if let Some(why) = event_run(on, path, slug)? {
                holds.push((path.to_path_buf(), why));
            }
        }
        for (holder, why) in holds {
            self.watch(&holder, Stay::Kept(why));
        }
        Ok(())
    }

    /// What the tickets of `map` keep, and the day the next one comes due.
    fn ticket_holds(
        &mut self,
        on: &Place<'_>,
        path: &Path,
        map: &Programme,
        (driven, today): (bool, NaiveDate),
    ) -> Result<Vec<(PathBuf, String)>, String> {
        let said = |error: load::ProgrammeError| error.to_string();
        let store = claim::Store::in_state_dir(on.state_dir);
        let standings = map
            .standings(
                on.git_gate,
                Some(&store),
                &release_waits::load(&release_waits::cache_dir(on.state_dir)),
                on.now,
            )
            .map_err(said)?;
        let key = claim::repo_key(&canonical(&path.join(".git")));
        let mut holds = Vec::new();
        for ticket in map
            .tickets
            .values()
            .filter(|one| one.status == Status::Open)
        {
            let named: Vec<PathBuf> = map
                .repos_of(on.git_gate, ticket)
                .map_err(said)?
                .iter()
                .map(|name| on.root.join(name))
                .collect();
            self.named.insert(
                (key.clone(), map.slug.clone(), ticket.id.clone()),
                named.clone(),
            );
            let Some(word) = standings
                .get(&ticket.id)
                .and_then(|standing| waits(standing, ticket, driven, today))
            else {
                if let (true, Some(due)) = (driven, ticket.due.filter(|due| *due > today)) {
                    self.programmes
                        .entry(path.to_path_buf())
                        .or_default()
                        .wake_on(due);
                }
                continue;
            };
            let why = format!("{}/{} is {word}", map.slug, ticket.id);
            if driven {
                holds.push((path.to_path_buf(), why.clone()));
            }
            holds.extend(named.into_iter().map(|dir| (dir, why.clone())));
            // A `held_on` ticket's repository is read for its closing, as a
            // pause's ticket is: it stays, or is cloned back.
            if word == "held" {
                for cause in &ticket.held_on {
                    if let Ok(dir) = pause::repository_named(on.git_gate, on.root, &cause.repo) {
                        let label =
                            format!("{}/{} is held on {}", map.slug, ticket.id, cause.label());
                        holds.push((on.root.join(dir), label));
                    }
                }
            }
        }
        Ok(holds)
    }
}

/// How a ticket keeps its repositories: in flight or held on any map, ready
/// on a driven one.
fn waits(
    standing: &Standing,
    ticket: &Ticket,
    driven: bool,
    today: NaiveDate,
) -> Option<&'static str> {
    match standing {
        Standing::InFlight { .. } => Some("in flight"),
        Standing::Held(_) | Standing::Review(_) => Some("held"),
        Standing::Frontier => {
            (driven && ticket.due.is_none_or(|due| due <= today)).then_some("ready")
        }
        Standing::Blocked(_) | Standing::Waiting(_) | Standing::Closed | Standing::OutOfScope => {
            None
        }
    }
}

fn day_of(now: i64) -> NaiveDate {
    chrono::DateTime::from_timestamp(now, 0)
        .unwrap_or_default()
        .with_timezone(&chrono::Local)
        .date_naive()
}

/// Whether a judgement run of the map is at work or about to be.
fn event_run(on: &Place<'_>, path: &Path, slug: &str) -> Result<Option<String>, String> {
    let dir = drive::programme_dir(on.state_dir, &claim_key(on.git_gate, path)?, slug);
    let file = dir.join("events.json");
    let store =
        drive::Store::read(&file).map_err(|error| format!("{}: {error}", file.display()))?;
    let busy = store.events.values().any(|entry| {
        entry.state == RunState::Pending
            || entry.pid.is_some_and(|pid| {
                greenlift_core::procs::same_process(pid, entry.process_start.as_deref())
            })
    });
    Ok(busy.then(|| format!("a judgement run of {slug} is at work")))
}

/// The key claims, launches and drive state name the checkout by.
fn claim_key(gate: &Gate, path: &Path) -> Result<String, String> {
    load::git_common_dir(gate, path)
        .map(|common| claim::repo_key(&common))
        .map_err(|error| error.to_string())
}

type Holders = Vec<(PathBuf, Stay)>;

/// The checkouts a live claim or a running launch of a programme of `path`
/// keeps: its own, and those the ticket names.
fn live_work_of(
    on: &Checkouts<'_>,
    path: &Path,
    named: &BTreeMap<(String, String, String), Vec<PathBuf>>,
) -> Result<(), Holders> {
    let key = match claim_key(on.git_gate, path) {
        Ok(key) => key,
        Err(why) => return Err(vec![(path.to_path_buf(), Stay::Unknown(why))]),
    };
    let tickets = match live_tickets(on, &key) {
        Ok(tickets) => tickets,
        Err(why) => return Err(vec![(path.to_path_buf(), Stay::Unknown(why))]),
    };
    let mut holders = Vec::new();
    for (slug, id) in tickets {
        let stay = Stay::Kept(format!("a session works {slug}/{id}"));
        holders.push((path.to_path_buf(), stay.clone()));
        let others = named.get(&(key.clone(), slug, id)).into_iter().flatten();
        holders.extend(others.map(|other| (other.clone(), stay.clone())));
    }
    if holders.is_empty() {
        Ok(())
    } else {
        Err(holders)
    }
}

/// The tickets of the repository `key` with a live claim or a launch that
/// still runs.
fn live_tickets(on: &Checkouts<'_>, key: &str) -> Result<BTreeSet<(String, String)>, String> {
    let store = claim::Store::in_state_dir(&on.state_dir);
    let mut live = BTreeSet::new();
    for programme in store.programmes().map_err(|error| error.to_string())? {
        if programme.repo_key == key {
            let ids = store
                .held_ids(&programme, on.now())
                .map_err(|error| error.to_string())?;
            live.extend(ids.into_iter().map(|id| (programme.slug.clone(), id)));
        }
    }
    let launches = record::launches_dir(&on.state_dir);
    let named = |error: std::io::Error| format!("{}: {error}", launches.display());
    let found = record::read_repository(&launches, key).map_err(named)?;
    if let Some(skipped) = found.skipped.first() {
        return Err(skipped.clone());
    }
    for one in found.records {
        let state = record::liveness(&one, on.now(), false, None);
        let result = record::read_result_file(&launches, &one.session).map_err(named)?;
        if record::judge(&one, state, result.as_deref()) == record::LaunchState::Running {
            live.insert((one.slug, one.ticket));
        }
    }
    Ok(live)
}

/// After the rename: no session took the checkout since the gates. Its key
/// is the one its git directory had, which no longer resolves.
pub(super) fn no_live_work(on: &Checkouts<'_>, path: &Path) -> Result<(), Stay> {
    let shared = on.shared();
    let own = claim::repo_key(&path.join(".git"));
    let mut keys: Names = shared
        .maps
        .named
        .keys()
        .map(|(key, _, _)| key.clone())
        .collect();
    keys.insert(own.clone());
    for key in keys {
        for (slug, id) in live_tickets(on, &key).map_err(Stay::Unknown)? {
            let names_it = key == own
                || shared
                    .maps
                    .named
                    .get(&(key.clone(), slug.clone(), id.clone()))
                    .is_some_and(|dirs| dirs.iter().any(|dir| dir == path));
            if names_it {
                return Err(Stay::Kept(format!("a session took {slug}/{id}")));
            }
        }
    }
    Ok(())
}

impl Checkouts<'_> {
    /// Nothing links to the checkout, holds a file in it or works a ticket
    /// of it: the gates of both sources.
    pub(super) fn in_use(&self, path: &Path) -> Result<(), Stay> {
        let shared = self.shared();
        if let Some(why) = &shared.failed {
            return Err(Stay::Unknown(why.clone()));
        }
        let links = shared
            .links
            .as_ref()
            .map_err(|why| Stay::Unknown(why.clone()))?;
        if links.iter().any(|target| target.starts_with(path)) {
            return Err(Stay::Kept(
                "a symlink or a clone outside it leads into it".into(),
            ));
        }
        let open = shared
            .open
            .as_ref()
            .map_err(|why| Stay::Unknown(why.clone()))?;
        not_open(open, path)?;
        shared.live.get(path).cloned().map_or(Ok(()), Err)
    }

    pub(super) fn not_watched(&self, path: &Path) -> Result<(), Stay> {
        self.shared()
            .maps
            .watched
            .get(path)
            .cloned()
            .map_or(Ok(()), Err)
    }
}
