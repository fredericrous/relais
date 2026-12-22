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
    pub started_ms: u128,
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

/// One pool of slots: who holds them and who waits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PoolView {
    pub name: String,
    pub cap: u32,
    pub holders: Vec<HolderView>,
    pub unrecorded: Unrecorded,
    pub queue: Vec<QueuedView>,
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
    /// row under the bar says the count is unknown, so nothing is hidden.
    fn counted(self) -> usize {
        match self {
            Self::Counted(count) => count,
            Self::Unknown => 0,
        }
    }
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

fn pool_lines(pool: &PoolView, context: &Context<'_>, width: usize) -> Vec<Vec<Cell>> {
    let glyphs = context.glyphs;
    let held = pool.holders.len() + pool.unrecorded.counted();
    let mut rows = vec![
        line(
            &format!("{}  cap {}", pool.name, pool.cap),
            Style::Bold,
            width,
        ),
        bar(held, pool.cap, width),
    ];
    if held == 0 && pool.queue.is_empty() && pool.unrecorded == Unrecorded::Counted(0) {
        rows.push(line("0 held, 0 waiting", Style::Dim, width));
        return rows;
    }
    for holder in &pool.holders {
        let suffix = format!(
            "{}{}",
            separator(glyphs),
            age(holder.started_ms, context.now_ms)
        );
        let text = fit(
            "  ",
            &named(&holder.repo, &holder.command, glyphs),
            &suffix,
            width,
            glyphs,
        );
        rows.push(line(&text, Style::Plain, width));
    }
    match pool.unrecorded {
        Unrecorded::Counted(0) => {}
        Unrecorded::Counted(count) => rows.push(line(
            &format!("  {count} held with no record"),
            Style::Dim,
            width,
        )),
        Unrecorded::Unknown => rows.push(line(
            "  held count unknown (the read was incomplete)",
            Style::Yellow,
            width,
        )),
    }
    for job in &pool.queue {
        let (prefix, style) = match job.place {
            Place::Waiting(position) => (format!("  #{} ", position + 1), Style::Yellow),
            Place::Gone => ("  #- ".to_string(), Style::Dim),
        };
        let suffix = format!(
            "{}{}",
            separator(glyphs),
            age(job.joined_ms, context.now_ms)
        );
        let text = fit(
            &prefix,
            &named(&job.repo, &job.command, glyphs),
            &suffix,
            width,
            glyphs,
        );
        rows.push(line(&text, style, width));
    }
    rows
}

fn header(context: &Context<'_>, width: usize) -> Vec<Cell> {
    match context.stale {
        None => line(
            &format!("relais slots  updated {}", context.updated),
            Style::Bold,
            width,
        ),
        Some(cause) => line(
            &format!(
                "relais slots  STALE since {}: {}",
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
const LIVE_LEGEND: &str = "[#] held  [ ] free  #n waiting  #- gone  ? help  q quit";
const ONCE_LEGEND: &str = "[#] held  [ ] free  #n waiting  #- gone";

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

/// The whole screen at `size`: header, the pools, a footer. Lines past the
/// rows there are become `+N more`.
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
    let mut body: Vec<Vec<Cell>> = Vec::new();
    for (index, pool) in pools.iter().enumerate() {
        if index > 0 {
            body.push(blank(width));
        }
        body.extend(pool_lines(pool, context, width));
    }
    let rows_for_body = height - 2;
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
        }
    }

    fn holder(repo: &str, command: &str, ago_s: u128) -> HolderView {
        HolderView {
            repo: repo.to_string(),
            command: command.to_string(),
            started_ms: NOW - ago_s * 1000,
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
    fn an_empty_pool_reads_zero_held_zero_waiting() {
        let lines = shown(&[pool(3, vec![], vec![])], (80, 24));
        assert!(lines.contains(&"[ ] [ ] [ ]".to_string()));
        assert!(lines.contains(&"0 held, 0 waiting".to_string()));
    }

    #[test]
    fn held_slots_fill_boxes_and_each_holder_has_a_line_with_its_age() {
        let holders = vec![
            holder("relais", "cargo test", 125),
            holder("amont", "clippy", 30),
        ];
        let lines = shown(&[pool(3, holders, vec![])], (80, 24));
        assert!(lines.contains(&"[#] [#] [ ]".to_string()));
        assert!(lines.contains(&"  relais - cargo test - 2m".to_string()));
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
        // title, bar, 3 queue rows, then "+N more": 2 + 12 = 14 lines, 5 shown, 9 hidden.
        assert!(
            lines.contains(&"+9 more (--height to see all)".to_string()),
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
            "relais slots  STALE since 12:00:00: reading /x: gone"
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
        assert!(lines.contains(&"  1 held with no record".to_string()));
    }

    #[test]
    fn an_incomplete_read_says_the_held_count_is_unknown() {
        let mut pool = pool(2, vec![holder("r", "c", 1)], vec![]);
        pool.unrecorded = Unrecorded::Unknown;
        let lines = shown(&[pool], (80, 24));
        assert!(lines.contains(&"[#] [ ]".to_string()), "{lines:?}");
        assert!(
            lines.iter().any(|l| l.contains("held count unknown")),
            "{lines:?}"
        );
        assert!(!lines.contains(&"0 held, 0 waiting".to_string()));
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

    #[test]
    fn a_wide_glyph_counts_as_one_cell_as_documented() {
        let rows = shown(&[pool(1, vec![holder("漢字", "c", 1)], vec![])], (40, 24));
        assert!(rows.iter().any(|row| row.starts_with("  漢字 - c")));
    }
}
