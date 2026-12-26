//! The slot viewer's pure part: pools of holders and waiting jobs to rows of
//! cells. It knows nothing of the slot directory, the clock or the terminal:
//! the time is an explicit `now_ms`, and the programme's demand is not here.
//!
//! The render types (`Cell`, `Style`, `GlyphSet`, `cut`) live in the
//! programme crate, which `programme graph` also draws with: moving them to
//! a neutral crate would touch every importer of both viewers, so this
//! module borrows them for now.
//!
//! Width is counted in `char`s, one cell each: the workspace has no
//! `unicode-width`, so a wide glyph (CJK, emoji) is unsupported and may
//! push a row past the pane.

use greenlift_programme::programme::render::{blank, cells, cut, Cell, GlyphSet, Style};

/// Narrower than this the view says the terminal is too small.
pub(crate) const MIN_WIDTH: usize = 40;
/// Shorter than this the view says the terminal is too small.
pub(crate) const MIN_HEIGHT: usize = 8;

/// A job that holds a slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HolderView {
    pub repo: String,
    pub command: String,
    /// When the job joined the queue.
    pub started_ms: u128,
    /// When the slot was granted, where a holder record tells.
    pub granted_ms: Option<u128>,
    pub pid: u32,
    /// How many slots this holder has.
    pub weight: usize,
}

/// Where a waiting job stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// Live, at this place in line (0 the head).
    Waiting(usize),
    /// Its waiter died; not numbered.
    Gone,
}

/// A job that waits for a slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct QueuedView {
    pub place: Place,
    pub repo: String,
    pub command: String,
    pub joined_ms: u128,
}

/// Why the free slots of a pool are open or shut, read at one instant. A
/// reading, not a verdict on any one waiter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Admission {
    Open,
    /// The last admission is less than the ramp old: this many seconds.
    Ramp {
        secs: u128,
    },
    Shut {
        load: f64,
        limit: u32,
    },
}

/// One pool of slots: who holds them and who waits.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PoolView {
    pub name: String,
    pub cap: u32,
    pub holders: Vec<HolderView>,
    pub unrecorded: Unrecorded,
    pub queue: Vec<QueuedView>,
    pub admission: Admission,
}

impl PoolView {
    /// The one held-slot count the title, the bar and the reason all use.
    pub(crate) fn held(&self) -> usize {
        let recorded: usize = self.holders.iter().map(|holder| holder.weight).sum();
        recorded + self.unrecorded.counted()
    }
}

/// Slots held by a job that left no record: how many, or that the read was
/// incomplete and the count cannot be told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unrecorded {
    Counted(usize),
    Unknown,
}

impl Unrecorded {
    /// The count for the bar and the totals; an unknown one draws as 0, and the
    /// title says the state is unknown, so nothing is hidden.
    fn counted(self) -> usize {
        match self {
            Self::Counted(count) => count,
            Self::Unknown => 0,
        }
    }
}

/// The event model runs alive on the host against the drive's cap for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct EventRunsView {
    pub live: u32,
    pub cap: u32,
    /// Programme stores that could not be read, so their runs are not counted.
    pub unreadable: usize,
}

/// The ticket sessions alive on the host against the cap `programme
/// capacity` reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TicketSessionsView {
    Counted {
        live: u32,
        cap: u32,
    },
    /// The claims could not be read: never shown as a count.
    NotCounted,
}

/// Where the frame is shown: the live viewer lists its keys, a plain frame
/// only what the marks mean.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Surface {
    #[cfg(any(unix, test))]
    Live,
    Once,
}

/// What the frame says besides the pools.
pub(crate) struct Context<'a> {
    pub now_ms: u128,
    /// `HH:MM:SS` of the last good read.
    pub updated: &'a str,
    /// Why the last read failed, while the pools shown are older than that.
    pub stale: Option<&'a str>,
    pub glyphs: GlyphSet,
    pub surface: Surface,
    /// A line that replaces the footer, such as the unknown-key answer.
    pub notice: Option<&'a str>,
    /// Cargo commands running outside the slots; `None` when it cannot be told.
    pub outside: Option<usize>,
    /// `None` when the event runs cannot be told.
    pub event_runs: Option<EventRunsView>,
    /// `None` before the live viewer has read them.
    pub ticket_sessions: Option<TicketSessionsView>,
    /// The home directory, shown as `~`.
    pub home: Option<&'a str>,
}

/// A duration in milliseconds as `42s`, `7m`, `3h` or `2d`; an age before
/// the epoch is zero.
pub(crate) fn age(from_ms: u128, now_ms: u128) -> String {
    let secs = now_ms.saturating_sub(from_ms) / 1000;
    match secs {
        0..=59 => format!("{secs}s"),
        60..=3599 => format!("{}m", secs / 60),
        3600..=86399 => format!("{}h", secs / 3600),
        _ => format!("{}d", secs / 86400),
    }
}

fn separator(glyphs: GlyphSet) -> &'static str {
    match glyphs {
        GlyphSet::Unicode => " · ",
        GlyphSet::Ascii => " - ",
    }
}

fn hard_cut(text: &str, width: usize) -> String {
    text.chars().take(width).collect()
}

/// `prefix`, `body` and `suffix` in `width`: the body gives way first, so the
/// place in line and the age stay.
fn fit(prefix: &str, body: &str, suffix: &str, width: usize, glyphs: GlyphSet) -> String {
    let fixed = prefix.chars().count() + suffix.chars().count();
    let room = width.saturating_sub(fixed);
    hard_cut(
        &format!("{prefix}{}{suffix}", cut(body, room, glyphs)),
        width,
    )
}

fn invisible(ch: char) -> bool {
    ch.is_control()
        || matches!(
            ch,
            '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{2064}'
                | '\u{feff}'
        )
}

/// `text` with every control or invisible character written out as an escape,
/// so a holder's own text can neither move the cursor nor end its row.
fn escaped(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            '\n' => "\\n".to_string(),
            '\r' => "\\r".to_string(),
            '\t' => "\\t".to_string(),
            ch if invisible(ch) => format!("\\u{{{:x}}}", u32::from(ch)),
            ch => ch.to_string(),
        })
        .collect()
}

fn named(repo: &str, command: &str, glyphs: GlyphSet) -> String {
    let repo = if repo.is_empty() {
        "-".to_string()
    } else {
        escaped(repo)
    };
    let command = if command.is_empty() {
        "-".to_string()
    } else {
        escaped(command)
    };
    format!("{repo}{}{command}", separator(glyphs))
}

/// `repo` with the home directory written `~`.
fn home_short(repo: &str, home: Option<&str>) -> String {
    let under_home = home
        .filter(|home| !home.is_empty())
        .and_then(|home| repo.strip_prefix(home))
        .filter(|rest| rest.is_empty() || rest.starts_with('/'));
    under_home.map_or_else(|| repo.to_string(), |rest| format!("~{rest}"))
}

fn last_component(repo: &str) -> &str {
    std::path::Path::new(repo)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(repo)
}

/// One holder or waiter before it is fitted to a width.
struct Job<'a> {
    prefix: &'a str,
    repo: &'a str,
    command: &'a str,
    age: String,
    waited: Option<String>,
}

/// The job's row in `width`: the repository goes to its last component first,
/// then `waited` drops, and only then is the command cut.
fn job_row(job: &Job<'_>, context: &Context<'_>, width: usize) -> String {
    let glyphs = context.glyphs;
    let sep = separator(glyphs);
    let age = format!("{sep}{}", job.age);
    let waited = job
        .waited
        .as_ref()
        .map(|waited| format!("{sep}waited {waited}"))
        .unwrap_or_default();
    let full = home_short(job.repo, context.home);
    let short = last_component(job.repo);
    let fits = |repo: &str, suffix: &str| {
        let text = format!("{}{}{suffix}", job.prefix, named(repo, job.command, glyphs));
        (text.chars().count() <= width).then_some(text)
    };
    let suffix = format!("{age}{waited}");
    fits(&full, &suffix)
        .or_else(|| fits(short, &suffix))
        .or_else(|| fits(short, &age))
        .unwrap_or_else(|| {
            fit(
                job.prefix,
                &named(short, job.command, glyphs),
                &age,
                width,
                glyphs,
            )
        })
}

fn line(text: &str, style: Style, width: usize) -> Vec<Cell> {
    let mut row = cells(&hard_cut(text, width), style);
    row.resize(
        width,
        Cell {
            ch: ' ',
            style: Style::Plain,
        },
    );
    row
}

fn bar(held: usize, cap: u32, width: usize) -> Vec<Cell> {
    let boxes = held.max(usize::try_from(cap).unwrap_or(usize::MAX));
    let mut row = Vec::new();
    for index in 0..boxes {
        if row.len() >= width {
            break;
        }
        if index > 0 {
            row.extend(blank(1));
        }
        if index < held {
            row.extend(cells("[#]", Style::Cyan));
        } else {
            row.extend(cells("[ ]", Style::Dim));
        }
    }
    row.truncate(width);
    row.extend(blank(width - row.len()));
    row
}

fn title(pool: &PoolView, context: &Context<'_>) -> String {
    match pool.unrecorded {
        Unrecorded::Unknown => format!(
            "{}  cap {}{}state unknown",
            pool.name,
            pool.cap,
            separator(context.glyphs)
        ),
        Unrecorded::Counted(_) => {
            format!("{}  {} of {} running", pool.name, pool.held(), pool.cap)
        }
    }
}

/// What to say about the free slots; `None` when there are none or the read
/// was incomplete.
fn reason(pool: &PoolView) -> Option<(String, Style)> {
    if pool.unrecorded == Unrecorded::Unknown {
        return None;
    }
    let cap = usize::try_from(pool.cap).unwrap_or(usize::MAX);
    let free = cap.saturating_sub(pool.held());
    if free == 0 {
        return None;
    }
    Some(match pool.admission {
        Admission::Open => (format!("  {free} free"), Style::Plain),
        Admission::Ramp { secs } => (
            format!("  {free} free, ramp: last start {secs}s ago"),
            Style::Plain,
        ),
        Admission::Shut { load, limit } => (
            format!("  {free} free, shut: load {load:.0} >= {limit}"),
            Style::Yellow,
        ),
    })
}

fn outside_line(outside: usize) -> String {
    let noun = if outside == 1 { "command" } else { "commands" };
    format!("  outside slots: {outside} cargo {noun}")
}

/// Where the live viewer sends a person for the unreadable stores' paths.
const UNREADABLE_HINT: &str = " (see greenlift slots --once)";

fn event_runs_row(runs: EventRunsView, surface: Surface, width: usize) -> Vec<Cell> {
    let EventRunsView {
        live,
        cap,
        unreadable,
    } = runs;
    // "running" gives way to the unreadable count, so 40 columns hold the row.
    let mut text = if unreadable == 0 {
        format!("event runs: {live} of {cap} running")
    } else {
        let maps = if unreadable == 1 { "map" } else { "maps" };
        format!("event runs: {live} of {cap} ({unreadable} {maps} unreadable)")
    };
    if unreadable > 0 && surface != Surface::Once && text.len() + UNREADABLE_HINT.len() <= width {
        text.push_str(UNREADABLE_HINT);
    }
    let style = if live >= cap {
        Style::Yellow
    } else {
        Style::Plain
    };
    line(&text, style, width)
}

fn ticket_sessions_row(sessions: TicketSessionsView, surface: Surface, width: usize) -> Vec<Cell> {
    let (text, style) = match sessions {
        TicketSessionsView::Counted { live, cap } => {
            let tail = if live > cap {
                ", over the cap"
            } else {
                " running"
            };
            let style = if live >= cap {
                Style::Yellow
            } else {
                Style::Plain
            };
            (format!("ticket sessions: {live} of {cap}{tail}"), style)
        }
        TicketSessionsView::NotCounted => {
            let mut text = "ticket sessions: not counted".to_string();
            if surface != Surface::Once && text.len() + UNREADABLE_HINT.len() <= width {
                text.push_str(UNREADABLE_HINT);
            }
            (text, Style::Yellow)
        }
    };
    line(&text, style, width)
}

fn holder_row(holder: &HolderView, context: &Context<'_>, width: usize) -> String {
    let since = holder.granted_ms.unwrap_or(holder.started_ms);
    let waited = holder
        .granted_ms
        .filter(|granted| granted.saturating_sub(holder.started_ms) >= 1000)
        .map(|granted| age(holder.started_ms, granted));
    let job = Job {
        prefix: "  ",
        repo: &holder.repo,
        command: &holder.command,
        age: age(since, context.now_ms),
        waited,
    };
    job_row(&job, context, width)
}

fn queued_row(queued: &QueuedView, context: &Context<'_>, width: usize) -> Vec<Cell> {
    let (prefix, style) = match queued.place {
        Place::Waiting(position) => (format!("  #{} ", position + 1), Style::Yellow),
        Place::Gone => ("  #- ".to_string(), Style::Dim),
    };
    let job = Job {
        prefix: &prefix,
        repo: &queued.repo,
        command: &queued.command,
        age: age(queued.joined_ms, context.now_ms),
        waited: None,
    };
    line(&job_row(&job, context, width), style, width)
}

/// The pool's block. The reason and outside rows sit above the bar, so a cut
/// screen never drops them.
fn pool_lines(pool: &PoolView, context: &Context<'_>, width: usize) -> Vec<Vec<Cell>> {
    let mut rows = vec![line(&title(pool, context), Style::Bold, width)];
    if let Some((text, style)) = reason(pool) {
        rows.push(line(&text, style, width));
    }
    if let Some(outside) = context
        .outside
        .filter(|_| pool.unrecorded != Unrecorded::Unknown)
    {
        rows.push(line(&outside_line(outside), Style::Plain, width));
    }
    rows.push(bar(pool.held(), pool.cap, width));
    let unrecorded = pool.unrecorded.counted();
    if !pool.holders.is_empty() || unrecorded > 0 {
        rows.push(line("running", Style::Bold, width));
    }
    for holder in &pool.holders {
        rows.push(line(
            &holder_row(holder, context, width),
            Style::Plain,
            width,
        ));
    }
    if unrecorded > 0 {
        rows.push(line(
            &format!("  {unrecorded} busy, details unknown"),
            Style::Dim,
            width,
        ));
    }
    if !pool.queue.is_empty() {
        let waiting = pool
            .queue
            .iter()
            .filter(|job| matches!(job.place, Place::Waiting(_)))
            .count();
        let label = if waiting == 0 {
            "queue (none waiting)".to_string()
        } else {
            format!("waiting ({waiting})")
        };
        rows.push(line(&label, Style::Bold, width));
    }
    for job in &pool.queue {
        rows.push(queued_row(job, context, width));
    }
    rows
}

fn header(context: &Context<'_>, width: usize) -> Vec<Cell> {
    match context.stale {
        None => line(
            &format!("greenlift slots  updated {}", context.updated),
            Style::Bold,
            width,
        ),
        Some(cause) => line(
            &format!(
                "greenlift slots  STALE since {}: {}",
                context.updated,
                cause.lines().next().unwrap_or_default()
            ),
            Style::Yellow,
            width,
        ),
    }
}

/// Narrower than this the live footer keeps the keys and drops the legend.
/// Below the legend's own width the keys-only footer is shown, so a cut
/// never takes `? help` and `q quit` (the legend is ASCII, `len` is its width).
#[cfg(any(unix, test))]
const NARROW_FOOTER: usize = LIVE_LEGEND.len();
#[cfg(any(unix, test))]
const KEYS_ONLY: &str = "? help  q quit";
#[cfg(any(unix, test))]
const LIVE_LEGEND: &str = "[#] busy  [ ] free  #n waiting  #- gone  ? help  q quit";
const ONCE_LEGEND: &str = "[#] busy  [ ] free  #n waiting  #- gone";

fn footer(context: &Context<'_>, width: usize) -> Vec<Cell> {
    if let Some(notice) = context.notice {
        return line(notice, Style::Bold, width);
    }
    let text = match context.surface {
        #[cfg(any(unix, test))]
        Surface::Live if width < NARROW_FOOTER => KEYS_ONLY,
        #[cfg(any(unix, test))]
        Surface::Live => LIVE_LEGEND,
        Surface::Once => ONCE_LEGEND,
    };
    line(text, Style::Dim, width)
}

/// The whole screen at `size`: header, the event runs and ticket sessions,
/// the pools, a footer.
/// Lines past the rows there are become `+N more`.
pub(crate) fn frame(
    pools: &[PoolView],
    context: &Context<'_>,
    size: (usize, usize),
) -> Vec<Vec<Cell>> {
    let (width, height) = size;
    if width < MIN_WIDTH || height < MIN_HEIGHT {
        return wrapped(
            &format!("terminal too small: {width}x{height}, need {MIN_WIDTH}x{MIN_HEIGHT}"),
            width,
            height,
        );
    }
    // First, so a long queue never pushes them off the screen.
    let mut body: Vec<Vec<Cell>> = context
        .event_runs
        .map(|runs| event_runs_row(runs, context.surface, width))
        .into_iter()
        .chain(
            context
                .ticket_sessions
                .map(|sessions| ticket_sessions_row(sessions, context.surface, width)),
        )
        .collect();
    let counts = body.len();
    if counts > 0 {
        body.push(blank(width));
    }
    for (index, pool) in pools.iter().enumerate() {
        if index > 0 {
            body.push(blank(width));
        }
        body.extend(pool_lines(pool, context, width));
    }
    let rows_for_body = height - 2;
    // On a short screen the blank gives its row to the pool's reason and
    // outside rows.
    if counts > 0 && body.len() > rows_for_body {
        body.remove(counts);
    }
    if body.len() > rows_for_body {
        let shown = rows_for_body - 1;
        let more = body.len() - shown;
        body.truncate(shown);
        let hint = match context.surface {
            #[cfg(any(unix, test))]
            Surface::Live => "enlarge the pane",
            Surface::Once => "--height to see all",
        };
        body.push(line(&format!("+{more} more ({hint})"), Style::Dim, width));
    }
    let mut rows = vec![header(context, width)];
    rows.extend(body);
    rows.resize(height - 1, blank(width));
    rows.push(footer(context, width));
    rows
}

/// `text` broken every `width` characters into at most `height` rows, for a
/// screen that has no pools to show.
pub(crate) fn wrapped(text: &str, width: usize, height: usize) -> Vec<Vec<Cell>> {
    let chars: Vec<char> = text.chars().collect();
    chars
        .chunks(width.max(1))
        .take(height.max(1))
        .map(|chunk| line(&chunk.iter().collect::<String>(), Style::Plain, width))
        .collect()
}

/// The key list that covers the screen while `?` is open.
#[cfg(unix)]
pub(crate) fn overlay(size: (usize, usize)) -> Vec<Vec<Cell>> {
    let (width, height) = size;
    let text = [
        "keys (any key closes this list)",
        "",
        "  ?        this list",
        "  q        quit",
        "  Ctrl-C   quit",
    ];
    text.iter()
        .take(height)
        .enumerate()
        .map(|(index, row)| {
            line(
                row,
                if index == 0 {
                    Style::Bold
                } else {
                    Style::Plain
                },
                width,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u128 = 10_000_000;

    fn context(glyphs: GlyphSet) -> Context<'static> {
        Context {
            now_ms: NOW,
            updated: "12:00:00",
            stale: None,
            glyphs,
            surface: Surface::Once,
            notice: None,
            outside: None,
            event_runs: None,
            ticket_sessions: None,
            home: None,
        }
    }

    fn holder(repo: &str, command: &str, ago_s: u128) -> HolderView {
        HolderView {
            repo: repo.to_string(),
            command: command.to_string(),
            started_ms: NOW - ago_s * 1000,
            granted_ms: None,
            pid: 1,
            weight: 1,
        }
    }

    fn waiting(position: usize, repo: &str, ago_s: u128) -> QueuedView {
        QueuedView {
            place: Place::Waiting(position),
            repo: repo.to_string(),
            command: "cargo test".to_string(),
            joined_ms: NOW - ago_s * 1000,
        }
    }

    fn pool(cap: u32, holders: Vec<HolderView>, queue: Vec<QueuedView>) -> PoolView {
        PoolView {
            name: "host slots".to_string(),
            cap,
            holders,
            unrecorded: Unrecorded::Counted(0),
            queue,
            admission: Admission::Open,
        }
    }

    fn text(rows: &[Vec<Cell>]) -> Vec<String> {
        rows.iter()
            .map(|row| {
                row.iter()
                    .map(|cell| cell.ch)
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect()
    }

    fn shown(pools: &[PoolView], size: (usize, usize)) -> Vec<String> {
        text(&frame(pools, &context(GlyphSet::Ascii), size))
    }

    #[test]
    fn an_empty_pool_reads_none_running_and_all_free() {
        let lines = shown(&[pool(3, vec![], vec![])], (80, 24));
        assert_eq!(
            &lines[1..4],
            ["host slots  0 of 3 running", "  3 free", "[ ] [ ] [ ]"]
        );
        assert!(!lines.iter().any(|l| l == "running"), "{lines:?}");
        assert!(!lines.iter().any(|l| l.starts_with("waiting")), "{lines:?}");
    }

    #[test]
    fn held_slots_fill_boxes_and_each_holder_has_a_line_with_its_age() {
        let holders = vec![
            holder("greenlift", "cargo test", 125),
            holder("amont", "clippy", 30),
        ];
        let lines = shown(&[pool(3, holders, vec![])], (80, 24));
        assert!(lines.contains(&"[#] [#] [ ]".to_string()));
        assert!(lines.contains(&"  greenlift - cargo test - 2m".to_string()));
        assert!(lines.contains(&"  amont - clippy - 30s".to_string()));
    }

    #[test]
    fn held_above_cap_draws_the_extra_holders() {
        let holders = vec![
            holder("a", "x", 1),
            holder("b", "y", 1),
            holder("c", "z", 1),
        ];
        let lines = shown(&[pool(2, holders, vec![])], (80, 24));
        assert!(lines.contains(&"[#] [#] [#]".to_string()));
    }

    #[test]
    fn only_waiting_jobs_are_numbered_and_a_gone_one_is_dim() {
        let mut queue = vec![
            waiting(0, "r1", 5),
            waiting(1, "r2", 4),
            waiting(2, "r3", 3),
        ];
        queue.insert(
            1,
            QueuedView {
                place: Place::Gone,
                repo: "dead".to_string(),
                command: "c".to_string(),
                joined_ms: NOW - 9000,
            },
        );
        let rows = frame(
            &[pool(1, vec![holder("h", "c", 1)], queue)],
            &context(GlyphSet::Ascii),
            (80, 24),
        );
        let lines = text(&rows);
        assert!(lines.iter().any(|l| l.starts_with("  #1 r1")));
        assert!(lines.iter().any(|l| l.starts_with("  #2 r2")));
        assert!(lines.iter().any(|l| l.starts_with("  #3 r3")));
        let gone = rows
            .iter()
            .find(|row| {
                row.iter()
                    .map(|c| c.ch)
                    .collect::<String>()
                    .contains("#- dead")
            })
            .expect("the gone job is listed");
        assert_eq!(gone[0].style, Style::Dim);
    }

    #[test]
    fn two_pools_are_two_blocks() {
        let mut second = pool(1, vec![], vec![]);
        second.name = "shared".to_string();
        let lines = shown(&[pool(1, vec![], vec![]), second], (80, 24));
        assert!(lines.iter().any(|l| l.starts_with("host slots")));
        assert!(lines.iter().any(|l| l.starts_with("shared")));
    }

    #[test]
    fn at_width_forty_long_text_is_cut_and_the_place_and_age_stay() {
        let long = "a-very-long-repository-name-indeed-and-longer";
        let lines = shown(&[pool(1, vec![], vec![waiting(0, long, 61)])], (40, 24));
        let row = lines
            .iter()
            .find(|l| l.starts_with("  #1"))
            .expect("queue row");
        assert!(row.chars().count() <= 40);
        assert!(row.ends_with("- 1m"), "{row}");
        assert!(row.contains('.'));
    }

    #[test]
    fn control_characters_in_a_holder_command_are_escaped() {
        let rows = shown(
            &[pool(
                2,
                vec![
                    holder("r", "a\u{1b}[2Jb\nc\u{200b}", 1),
                    holder("s", "plain", 1),
                ],
                vec![],
            )],
            (80, 12),
        );
        let joined = rows.join("\n");
        assert!(!joined.contains('\u{1b}'), "{joined:?}");
        assert!(!joined.contains('\u{200b}'), "{joined:?}");
        let holders: Vec<&String> = rows
            .iter()
            .filter(|row| row.contains("r - ") || row.contains("s - "))
            .collect();
        assert_eq!(holders.len(), 2, "{rows:?}");
        assert!(holders[0].contains("a\\u{1b}[2Jb\\nc\\u{200b}"), "{rows:?}");
    }

    #[test]
    fn a_small_queue_area_says_how_many_are_hidden() {
        let queue: Vec<QueuedView> = (0..12).map(|n| waiting(n, "r", 1)).collect();
        let lines = shown(&[pool(1, vec![], queue)], (80, 8));
        assert_eq!(lines.len(), 8);
        // title, reason, bar, label, 1 queue row, then "+N more": 16 lines, 5 shown, 11 hidden.
        assert!(
            lines.contains(&"+11 more (--height to see all)".to_string()),
            "{lines:?}"
        );
    }

    #[test]
    fn below_forty_by_eight_it_says_the_terminal_is_too_small() {
        let lines = shown(&[pool(1, vec![], vec![])], (39, 24));
        assert_eq!(lines, ["terminal too small: 39x24, need 40x8"]);
        assert!(lines.iter().all(|row| row.chars().count() <= 39));
        let lines = shown(&[pool(1, vec![], vec![])], (80, 7));
        assert_eq!(lines, ["terminal too small: 80x7, need 40x8"]);
    }

    #[test]
    fn ascii_uses_no_non_ascii_and_unicode_uses_the_dot_separator() {
        let pools = [pool(1, vec![holder("r", "c", 1)], vec![waiting(0, "r", 1)])];
        let ascii = text(&frame(&pools, &context(GlyphSet::Ascii), (80, 24))).join("\n");
        assert!(ascii.is_ascii(), "{ascii}");
        let unicode = text(&frame(&pools, &context(GlyphSet::Unicode), (80, 24))).join("\n");
        assert!(unicode.contains(" · "));
    }

    #[test]
    fn a_stale_frame_says_so_in_the_header() {
        let mut stale = context(GlyphSet::Ascii);
        stale.stale = Some("reading /x: gone\nmore");
        let lines = text(&frame(&[pool(1, vec![], vec![])], &stale, (80, 24)));
        assert_eq!(
            lines[0],
            "greenlift slots  STALE since 12:00:00: reading /x: gone"
        );
    }

    #[test]
    fn the_footer_fits_eighty_columns_and_a_notice_replaces_it() {
        let mut live = context(GlyphSet::Ascii);
        live.surface = Surface::Live;
        let lines = text(&frame(&[pool(1, vec![], vec![])], &live, (80, 24)));
        let footer = lines.last().expect("footer");
        assert!(footer.chars().count() <= 80);
        assert!(footer.contains("q quit"));
        live.notice = Some("no such key; ? for help");
        let lines = text(&frame(&[pool(1, vec![], vec![])], &live, (80, 24)));
        assert_eq!(
            lines.last().map(String::as_str),
            Some("no such key; ? for help")
        );
    }

    #[test]
    fn ages_saturate_and_pick_a_unit() {
        assert_eq!(age(NOW + 5000, NOW), "0s");
        assert_eq!(age(0, 59_999), "59s");
        assert_eq!(age(0, 3_600_000), "1h");
        assert_eq!(age(0, 2 * 86_400_000), "2d");
        assert_eq!(age(0, u128::MAX), format!("{}d", u128::MAX / 1000 / 86400));
    }

    #[test]
    fn unrecorded_holders_count_as_held() {
        let mut pool = pool(2, vec![], vec![]);
        pool.unrecorded = Unrecorded::Counted(1);
        let lines = shown(&[pool], (80, 24));
        assert!(lines.contains(&"[#] [ ]".to_string()));
        assert!(lines.contains(&"  1 busy, details unknown".to_string()));
    }

    #[test]
    fn an_incomplete_read_says_the_held_count_is_unknown() {
        let mut pool = pool(2, vec![holder("r", "c", 1)], vec![]);
        pool.unrecorded = Unrecorded::Unknown;
        let lines = shown(&[pool], (80, 24));
        assert!(lines.contains(&"[#] [ ]".to_string()), "{lines:?}");
        assert_eq!(lines[1], "host slots  cap 2 - state unknown");
        assert_eq!(lines[2], "[#] [ ]", "no reason row above the bar");
    }

    fn with_outside(pools: &[PoolView], size: (usize, usize), outside: usize) -> Vec<String> {
        let mut context = context(GlyphSet::Ascii);
        context.outside = Some(outside);
        text(&frame(pools, &context, size))
    }

    #[test]
    fn each_status_variant_has_its_title_and_reason_row() {
        let mut full = pool(1, vec![holder("r", "c", 1)], vec![]);
        full.admission = Admission::Shut {
            load: 490.0,
            limit: 14,
        };
        let lines = shown(&[full], (80, 24));
        assert_eq!(&lines[1..3], ["host slots  1 of 1 running", "[#]"]);

        let mut shut = pool(3, vec![holder("r", "c", 1)], vec![]);
        shut.admission = Admission::Shut {
            load: 490.2,
            limit: 14,
        };
        let lines = shown(&[shut.clone()], (80, 24));
        assert_eq!(
            &lines[1..3],
            [
                "host slots  1 of 3 running",
                "  2 free, shut: load 490 >= 14"
            ]
        );

        shut.admission = Admission::Ramp { secs: 12 };
        assert_eq!(
            shown(&[shut.clone()], (80, 24))[2],
            "  2 free, ramp: last start 12s ago"
        );
        shut.admission = Admission::Open;
        assert_eq!(shown(&[shut], (80, 24))[2], "  2 free");
    }

    #[test]
    fn a_holder_shows_its_age_since_the_grant_and_how_long_it_waited() {
        let mut held = holder("greenlift", "cargo test", 2948);
        held.granted_ms = Some(NOW - 8000);
        let lines = shown(&[pool(1, vec![held.clone()], vec![])], (80, 24));
        assert!(
            lines.contains(&"  greenlift - cargo test - 8s - waited 49m".to_string()),
            "{lines:?}"
        );
        held.granted_ms = Some(held.started_ms + 999);
        let lines = shown(&[pool(1, vec![held.clone()], vec![])], (80, 24));
        assert!(!lines.iter().any(|l| l.contains("waited")), "{lines:?}");
        held.granted_ms = None;
        let lines = shown(&[pool(1, vec![held], vec![])], (80, 24));
        assert!(
            lines.contains(&"  greenlift - cargo test - 49m".to_string()),
            "{lines:?}"
        );
    }

    #[test]
    fn a_long_row_shortens_the_path_then_drops_waited_then_cuts_the_command() {
        let mut held = holder("/home/me/code/greenlift-wt", "pre-push-probe", 100);
        held.granted_ms = Some(NOW - 8000);
        let pools = [pool(1, vec![held], vec![])];
        let row = |width: usize| {
            let mut context = context(GlyphSet::Ascii);
            context.home = Some("/home/me");
            text(&frame(&pools, &context, (width, 24)))
                .into_iter()
                .find(|l| l.contains("greenlift-wt"))
                .expect("holder row")
        };
        assert_eq!(
            row(80),
            "  ~/code/greenlift-wt - pre-push-probe - 8s - waited 1m"
        );
        assert_eq!(row(51), "  greenlift-wt - pre-push-probe - 8s - waited 1m");
        assert_eq!(row(40), "  greenlift-wt - pre-push-probe - 8s");
        let cut = shown(
            &[pool(1, vec![holder("/a/repo", &"x".repeat(60), 8)], vec![])],
            (40, 24),
        );
        assert!(
            cut.iter()
                .any(|l| l.starts_with("  repo - xxx") && l.ends_with("- 8s")),
            "{cut:?}"
        );
    }

    #[test]
    fn the_outside_row_is_drawn_only_when_the_count_is_known() {
        let idle = [pool(3, vec![], vec![])];
        assert!(!shown(&idle, (80, 24)).iter().any(|l| l.contains("outside")));
        assert_eq!(
            with_outside(&idle, (80, 24), 7)[3],
            "  outside slots: 7 cargo commands"
        );
        assert_eq!(
            with_outside(&idle, (80, 24), 1)[3],
            "  outside slots: 1 cargo command"
        );
        let mut unknown = pool(3, vec![], vec![]);
        unknown.unrecorded = Unrecorded::Unknown;
        assert!(!with_outside(&[unknown], (80, 24), 7)
            .iter()
            .any(|l| l.contains("outside")));
    }

    #[test]
    fn seventeen_waiters_never_push_the_reason_or_outside_rows_off() {
        let queue = (0..17).map(|n| waiting(n, "r", 1)).collect();
        let mut shut = pool(3, vec![holder("r", "c", 1)], queue);
        shut.admission = Admission::Shut {
            load: 490.0,
            limit: 14,
        };
        let lines = with_outside(&[shut.clone()], (80, 24), 7);
        assert_eq!(lines[2], "  2 free, shut: load 490 >= 14");
        assert_eq!(lines[3], "  outside slots: 7 cargo commands");
        assert!(lines.contains(&"waiting (17)".to_string()), "{lines:?}");
        assert!(lines.iter().any(|l| l.starts_with('+')), "{lines:?}");
        let narrow = with_outside(&[shut], (40, 24), 7);
        assert_eq!(narrow[2], "  2 free, shut: load 490 >= 14");
        assert_eq!(narrow[3], "  outside slots: 7 cargo commands");
        assert!(narrow.iter().all(|l| l.chars().count() <= 40));
        assert_eq!(
            narrow.last().map(String::as_str),
            Some("[#] busy  [ ] free  #n waiting  #- gone")
        );
    }

    #[test]
    fn a_queue_of_gone_jobs_only_says_none_is_waiting() {
        let mut gone = waiting(0, "r", 1);
        gone.place = Place::Gone;
        let lines = shown(&[pool(1, vec![], vec![gone])], (80, 24));
        assert!(
            lines.contains(&"queue (none waiting)".to_string()),
            "{lines:?}"
        );
    }

    #[test]
    fn the_ramp_and_unknown_rows_fit_forty_columns() {
        let mut ramp = pool(3, vec![holder("r", "c", 1)], vec![]);
        ramp.admission = Admission::Ramp { secs: 59 };
        assert_eq!(
            shown(&[ramp], (40, 24))[2],
            "  2 free, ramp: last start 59s ago"
        );
        let mut unknown = pool(3, vec![], vec![]);
        unknown.unrecorded = Unrecorded::Unknown;
        assert_eq!(
            shown(&[unknown], (40, 24))[1],
            "host slots  cap 3 - state unknown"
        );
    }

    #[test]
    fn a_holder_of_two_slots_fills_two_boxes() {
        let mut heavy = holder("r", "c", 1);
        heavy.weight = 2;
        let lines = shown(&[pool(3, vec![heavy], vec![])], (80, 24));
        assert_eq!(
            &lines[1..4],
            ["host slots  2 of 3 running", "  1 free", "[#] [#] [ ]"]
        );
    }

    #[test]
    fn the_bar_is_bounded_by_the_width_whatever_the_cap() {
        let row = bar(0, u32::MAX, 40);
        assert_eq!(row.len(), 40);
        let row = bar(2, u32::MAX, 10);
        assert_eq!(row.len(), 10);
    }

    #[test]
    fn a_narrow_live_footer_keeps_the_keys_and_the_legend_explains_gone() {
        let mut live = context(GlyphSet::Ascii);
        live.surface = Surface::Live;
        let lines = text(&frame(&[pool(1, vec![], vec![])], &live, (40, 24)));
        assert_eq!(lines.last().map(String::as_str), Some("? help  q quit"));
        let lines = text(&frame(&[pool(1, vec![], vec![])], &live, (80, 24)));
        assert!(lines.last().is_some_and(|l| l.contains("#- gone")));
        let once = shown(&[pool(1, vec![], vec![])], (40, 24));
        assert!(once.last().is_some_and(|l| l.contains("#- gone")));
    }

    #[test]
    fn no_width_cuts_the_keys_off_the_live_footer() {
        let mut live = context(GlyphSet::Ascii);
        live.surface = Surface::Live;
        for width in 40..=90 {
            let lines = text(&frame(&[pool(1, vec![], vec![])], &live, (width, 24)));
            let footer = lines.last().expect("footer");
            assert!(footer.contains("q quit"), "width {width}: {footer:?}");
        }
    }

    fn with_event_runs(
        pools: &[PoolView],
        size: (usize, usize),
        runs: Option<EventRunsView>,
    ) -> Vec<Vec<Cell>> {
        let mut context = context(GlyphSet::Ascii);
        context.event_runs = runs;
        frame(pools, &context, size)
    }

    fn event_runs(live: u32, cap: u32, unreadable: usize) -> Option<EventRunsView> {
        Some(EventRunsView {
            live,
            cap,
            unreadable,
        })
    }

    #[test]
    fn the_event_run_row_comes_first_and_is_yellow_only_at_or_over_the_cap() {
        let pools = [pool(1, vec![], vec![])];
        for (live, style) in [
            (0, Style::Plain),
            (4, Style::Plain),
            (5, Style::Yellow),
            (6, Style::Yellow),
        ] {
            let rows = with_event_runs(&pools, (80, 24), event_runs(live, 5, 0));
            assert_eq!(text(&rows)[1], format!("event runs: {live} of 5 running"));
            assert_eq!(rows[1][0].style, style, "{live} of 5");
            assert_eq!(text(&rows)[2], "");
            assert_eq!(text(&rows)[3], "host slots  0 of 1 running");
        }
    }

    #[test]
    fn an_unreadable_store_drops_the_word_running_and_fits_forty_columns() {
        let pools = [pool(1, vec![], vec![])];
        let rows = with_event_runs(&pools, (40, 24), event_runs(4, 5, 1));
        assert_eq!(text(&rows)[1], "event runs: 4 of 5 (1 map unreadable)");
        let rows = with_event_runs(&pools, (40, 24), event_runs(4, 5, 2));
        assert_eq!(text(&rows)[1], "event runs: 4 of 5 (2 maps unreadable)");
    }

    #[test]
    fn the_live_viewer_says_where_an_unreadable_store_is_named_when_it_fits() {
        let mut context = context(GlyphSet::Ascii);
        context.event_runs = event_runs(4, 5, 1);
        context.surface = Surface::Live;
        let row =
            |width| text(&frame(&[pool(1, vec![], vec![])], &context, (width, 24)))[1].clone();
        assert_eq!(row(40), "event runs: 4 of 5 (1 map unreadable)");
        assert_eq!(
            row(80),
            "event runs: 4 of 5 (1 map unreadable) (see greenlift slots --once)"
        );
    }

    #[test]
    fn unknown_event_runs_leave_no_row() {
        let rows = with_event_runs(&[pool(1, vec![], vec![])], (80, 24), None);
        assert!(!text(&rows).iter().any(|l| l.contains("event runs")));
    }

    #[test]
    fn seventeen_waiters_on_eight_rows_keep_the_event_run_row() {
        let queue = (0..17).map(|n| waiting(n, "r", 1)).collect();
        let rows = with_event_runs(&[pool(3, vec![], queue)], (40, 8), event_runs(4, 5, 0));
        assert_eq!(rows.len(), 8);
        assert_eq!(text(&rows)[1], "event runs: 4 of 5 running");
    }

    #[test]
    fn a_short_screen_keeps_both_counts_and_the_outside_row() {
        let queue = (0..17).map(|n| waiting(n, "r", 1)).collect();
        let mut context = context(GlyphSet::Ascii);
        context.event_runs = event_runs(4, 5, 0);
        context.ticket_sessions = Some(TicketSessionsView::Counted { live: 4, cap: 5 });
        context.outside = Some(2);
        let mut shut = pool(3, vec![], queue);
        shut.admission = Admission::Shut {
            load: 36.0,
            limit: 14,
        };
        let rows = text(&frame(&[shut], &context, (40, 8)));
        assert_eq!(rows[1], "event runs: 4 of 5 running");
        assert_eq!(rows[2], "ticket sessions: 4 of 5 running");
        assert_eq!(rows[4], "  3 free, shut: load 36 >= 14");
        assert_eq!(rows[5], "  outside slots: 2 cargo commands");
        assert!(rows[6].starts_with('+'), "{rows:?}");
    }

    #[test]
    fn uncounted_ticket_sessions_point_the_live_viewer_to_once() {
        let mut context = context(GlyphSet::Ascii);
        context.surface = Surface::Live;
        context.ticket_sessions = Some(TicketSessionsView::NotCounted);
        let rows = text(&frame(&[pool(1, vec![], vec![])], &context, (80, 24)));
        assert_eq!(
            rows[1],
            "ticket sessions: not counted (see greenlift slots --once)"
        );
    }

    #[test]
    fn the_ticket_session_row_sits_under_the_event_runs() {
        let pools = [pool(1, vec![], vec![])];
        for (sessions, said, style) in [
            (
                TicketSessionsView::Counted { live: 4, cap: 5 },
                "ticket sessions: 4 of 5 running",
                Style::Plain,
            ),
            (
                TicketSessionsView::Counted { live: 5, cap: 5 },
                "ticket sessions: 5 of 5 running",
                Style::Yellow,
            ),
            (
                TicketSessionsView::Counted { live: 10, cap: 5 },
                "ticket sessions: 10 of 5, over the cap",
                Style::Yellow,
            ),
            (
                TicketSessionsView::NotCounted,
                "ticket sessions: not counted",
                Style::Yellow,
            ),
        ] {
            let mut context = context(GlyphSet::Ascii);
            context.event_runs = event_runs(1, 5, 0);
            context.ticket_sessions = Some(sessions);
            let rows = frame(&pools, &context, (80, 24));
            assert_eq!(text(&rows)[2], said);
            assert_eq!(rows[2][0].style, style, "{said}");
            assert_eq!(text(&rows)[3], "");
        }
    }

    #[test]
    fn a_wide_glyph_counts_as_one_cell_as_documented() {
        let rows = shown(&[pool(1, vec![holder("漢字", "c", 1)], vec![])], (40, 24));
        assert!(rows.iter().any(|row| row.starts_with("  漢字 - c")));
    }
}
