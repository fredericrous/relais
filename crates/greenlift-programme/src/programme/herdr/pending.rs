use std::path::Path;

/// A launch the skip stamp passed over, kept until herdr answers again.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Pending {
    pub tab: String,
    pub pane: String,
    pub command: String,
    /// The command of the tab's map pane; absent in entries queued before maps.
    #[serde(default)]
    pub map: Option<String>,
    pub at: i64,
}

/// The most skipped launches kept, and how long one waits for its pane.
pub(super) const PENDING_CAP: usize = 12;
pub(super) const PENDING_AGE: i64 = 24 * 3600;
/// How many seconds old another take's claim must be before this take adopts it.
pub(super) const CLAIM_STALE: i64 = 300;
/// A queue claimed by a take: this prefix, the claim time and the taker's pid.
pub(super) const TAKING: &str = "herdr-pending.taking.";
/// Suffix of the marker a take creates beside a stale leftover to claim it.
pub(super) const CLAIM_MARK: &str = ".claim";

pub(super) fn pending_path(watch_dir: &Path) -> std::path::PathBuf {
    watch_dir.join("herdr-pending")
}

/// Appends `entry` to the launches waiting for a pane, and gives the error
/// when it was not written. A failure is not fatal: a viewer is never worth
/// failing a launch, but the caller logs it (`note_unqueued`).
pub fn queue_pending(watch_dir: &Path, entry: &Pending) -> Result<(), String> {
    use std::io::Write;
    let _ = std::fs::create_dir_all(watch_dir);
    let line = serde_json::to_string(entry).map_err(|error| error.to_string())?;
    let path = pending_path(watch_dir);
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .and_then(|mut file| writeln!(file, "{line}"))
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// Takes the waiting launches, oldest first: the file is renamed away before
/// it is read, so an entry appended meanwhile lands in a new queue file for
/// the next take. Entries older than a day are dropped, and only the newest
/// `PENDING_CAP` stay.
pub fn take_pending(watch_dir: &Path, now: i64) -> Vec<Pending> {
    take_pending_with(watch_dir, now, || {})
}

// holds-until: 2027-03-31 — moved unchanged by t35; splitting the function is its own change
/// [`take_pending`], running `after_claim` once the queue is renamed and
/// before it is read: the point a concurrent append used to be lost at.
pub(super) fn take_pending_with(
    watch_dir: &Path,
    now: i64,
    after_claim: impl FnOnce(),
) -> Vec<Pending> {
    // Each take renames the queue to its own name, so two takes never
    // replace one another's claim. Another take's claim is read only once it
    // is `CLAIM_STALE` old, a crash's leftover; a live take is left alone. A
    // file that cannot be read stays for the next take.
    let mine = watch_dir.join(format!("{TAKING}{now}.{}", std::process::id()));
    // holds-until: an append that opened the queue before the rename and
    // writes after the read lands in the claimed file and is lost (one
    // `writeln`); a launch that races a tick this closely has no pane, which
    // f142 accepts. It ends if a viewer's pane becomes required: then
    // `queue_pending` takes a `LockFile` shared with this take.
    let _ = std::fs::rename(pending_path(watch_dir), &mine);
    after_claim();
    let mut text = String::new();
    let candidates: Vec<std::path::PathBuf> = std::fs::read_dir(watch_dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(TAKING) && !name.ends_with(CLAIM_MARK))
        })
        .filter(|path| {
            // The claim time is in the name: a rename keeps the queue's own
            // mtime, which says nothing of when it was claimed.
            *path == mine
                || path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .and_then(|name| name.strip_prefix(TAKING))
                    .and_then(|rest| rest.split('.').next())
                    .and_then(|time| time.parse::<i64>().ok())
                    .is_none_or(|claimed| now - claimed >= CLAIM_STALE)
        })
        .collect();
    for path in candidates {
        // A stale leftover is claimed by creating a marker beside it, which
        // only one take can do on any platform (a rename of an open path can
        // succeed twice on Windows): two takes meeting the same file never
        // both read it. The take's own claim needs none.
        let marker = (path != mine).then(|| {
            let mut name = path.clone().into_os_string();
            name.push(CLAIM_MARK);
            std::path::PathBuf::from(name)
        });
        if let Some(marker) = &marker {
            if std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(marker)
                .is_err()
            {
                // Another take holds it. A marker left by a crashed take
                // goes once `CLAIM_STALE` old, and the file is taken next time.
                let old = std::fs::metadata(marker)
                    .and_then(|meta| meta.modified())
                    .ok()
                    .and_then(|time| time.elapsed().ok())
                    .is_some_and(|age| age.as_secs() as i64 >= CLAIM_STALE);
                // holds-until: the age check and the removal are two steps; a
                // take that stalls between them can delete a fresh marker and
                // let a third take read the file too (a double pane). It ends
                // if a viewer's pane becomes required: `LockFile` then.
                if old {
                    let _ = std::fs::remove_file(marker);
                }
                continue;
            }
        }
        // A file that cannot be read stays for the next take.
        if let Ok(read) = std::fs::read_to_string(&path) {
            text.push_str(&read);
            if !text.ends_with('\n') {
                text.push('\n');
            }
            let _ = std::fs::remove_file(&path);
        }
        if let Some(marker) = &marker {
            let _ = std::fs::remove_file(marker);
        }
    }
    let mut all: Vec<Pending> = text
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .filter(|entry: &Pending| now - entry.at < PENDING_AGE)
        .collect();
    // A ticket queued twice keeps its newest entry, whatever order the claim
    // files were read in.
    let mut seen = std::collections::HashSet::new();
    all.sort_by_key(|entry| entry.at);
    all.reverse();
    all.retain(|entry| seen.insert((entry.tab.clone(), entry.pane.clone())));
    all.reverse();
    all.sort_by_key(|entry| entry.at);
    let extra = all.len().saturating_sub(PENDING_CAP);
    all.drain(..extra);
    all
}

/// One line in the watch log for a launch the stamp skipped.
pub fn note_skipped(watch_dir: &Path, ticket: &str, now: i64) {
    let when = super::super::watch::resume::utc_stamp(now);
    let line =
        format!("{when} - herdr: skipped; {ticket} gets its pane when herdr answers tickets=-\n");
    let _ = super::super::watch::resume::append_log(
        &super::super::watch::resume::log_path(watch_dir),
        &[line],
    );
}

/// One watch-log line for a launch whose queue entry could not be written:
/// it gets no pane later, and the line names it and the error.
pub fn note_unqueued(watch_dir: &Path, ticket: &str, error: &str, now: i64) {
    let when = super::super::watch::resume::utc_stamp(now);
    let error = error.replace(['\r', '\n'], " ");
    let line =
        format!("{when} - herdr: could not queue; {ticket} gets no pane ({error}) tickets=-\n");
    let _ = super::super::watch::resume::append_log(
        &super::super::watch::resume::log_path(watch_dir),
        &[line],
    );
}
