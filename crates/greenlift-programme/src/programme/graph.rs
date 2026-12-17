//! The ticket graph of one programme as a fixed-size text frame (f190): a
//! pure calculation from tickets, their states and a pane size to styled
//! cells. Columns are dependency depth, left to right; a column taller than
//! the pane spills into sub-columns, so the graph grows only sideways.
//! Nothing here reads a file, the clock or the terminal.

use std::collections::BTreeMap;

use super::frontier::format_age;

/// Cells one node occupies, the last always blank.
pub const NODE_WIDTH: usize = 24;
const NODE_CONTENT: usize = NODE_WIDTH - 1;
/// Cells between two adjacent columns: a stub, up to [`MAX_LANES`] lanes,
/// a stub and a blank.
pub const GUTTER_WIDTH: usize = 7;
pub const MAX_LANES: usize = 4;
pub const MIN_WIDTH: usize = 40;
pub const MIN_HEIGHT: usize = 6;
/// The footer is the first line dropped in a short pane.
const FOOTER_MIN_HEIGHT: usize = 8;
const KEYS_HINT: &str = " ? keys";
/// The undrawn blockers named at the head of a node; more are counted.
const MARKS_SHOWN: usize = 2;

/// What a ticket is doing, as the map draws it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeState {
    /// A live session works it, launched this many seconds ago.
    Worked {
        age_secs: u64,
    },
    /// Open, unblocked and unheld.
    Ready,
    /// Held by a branch or a claim with no live session, or by a handoff.
    Held,
    Blocked,
    Closed,
    OutOfScope,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphTicket {
    pub id: String,
    pub name: String,
    pub state: NodeState,
    pub blocked_by: Vec<String>,
}

/// One programme's tickets, in id order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphInput {
    pub slug: String,
    /// A paused programme draws no ticket as ready.
    pub paused: bool,
    pub tickets: Vec<GraphTicket>,
}

impl GraphInput {
    pub fn state_of(&self, ticket: &GraphTicket) -> NodeState {
        match (ticket.state, self.paused) {
            (NodeState::Ready, true) => NodeState::Blocked,
            (state, _) => state,
        }
    }
}

/// Why a graph cannot be laid out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutError {
    /// These tickets block each other, directly or through others.
    Cycle(Vec<String>),
}

impl std::fmt::Display for LayoutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cycle(ids) => {
                write!(f, "tickets block each other in a cycle: {}", ids.join(", "))
            }
        }
    }
}

impl std::error::Error for LayoutError {}

/// Where a ticket sits: its dependency depth, and the visual column and row
/// that depth's spill gave it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Placed {
    pub depth: usize,
    pub column: usize,
    pub row: usize,
}

/// One drawn edge group: every drawn blocker of a target shares a lane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lane {
    pub target: usize,
    pub sources: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// One entry per input ticket, in the input's order.
    pub placed: Vec<Placed>,
    /// Visual columns, spilled sub-columns included.
    pub columns: usize,
    /// `lanes[c]` is the gutter between visual columns `c` and `c + 1`.
    pub lanes: Vec<Vec<Lane>>,
    /// The ids written as `◂id` at the head of a ticket's name, because the
    /// edge from them is not drawn.
    pub marks: Vec<Vec<String>>,
}

/// The first `-` segment of the id that holds a digit (`t71` in
/// `an-t71-bot-tokens`, `f12` in `f12-name`); with none, the first segment.
/// A programme whose ids share a prefix (`an-…`) would otherwise show that
/// prefix on every node.
pub fn short_id(id: &str) -> &str {
    id.split('-')
        .find(|segment| segment.contains(|c: char| c.is_ascii_digit()))
        .unwrap_or_else(|| id.split('-').next().unwrap_or(id))
}

/// The order of ticket ids within a column: by their letter prefix, then by
/// their number read as a number (`f12` before `f105`), then the rest.
fn id_order(id: &str) -> (&str, u64, &str) {
    let digits_at = id.find(|c: char| c.is_ascii_digit()).unwrap_or(id.len());
    let (prefix, rest) = id.split_at(digits_at);
    let digits_end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    let (digits, tail) = rest.split_at(digits_end);
    (prefix, digits.parse().unwrap_or(u64::MAX), tail)
}

/// A depth-first walk over the blockers: the depth of each ticket found so
/// far, and the tickets on the path being walked.
struct DepthWalk<'a> {
    ids: &'a [&'a str],
    blockers: &'a [Vec<usize>],
    memo: Vec<Option<usize>>,
    path: Vec<usize>,
}

impl<'a> DepthWalk<'a> {
    fn new(ids: &'a [&'a str], blockers: &'a [Vec<usize>]) -> Self {
        Self {
            ids,
            blockers,
            memo: vec![None; ids.len()],
            path: Vec::new(),
        }
    }

    fn visit(&mut self, at: usize) -> Result<usize, LayoutError> {
        if let Some(depth) = self.memo[at] {
            return Ok(depth);
        }
        if let Some(start) = self.path.iter().position(|&seen| seen == at) {
            let mut cycle: Vec<String> = self.path[start..]
                .iter()
                .map(|&i| self.ids[i].to_string())
                .collect();
            cycle.sort();
            return Err(LayoutError::Cycle(cycle));
        }
        self.path.push(at);
        let mut depth = 0;
        for &blocker in &self.blockers[at] {
            depth = depth.max(self.visit(blocker)? + 1);
        }
        self.path.pop();
        self.memo[at] = Some(depth);
        Ok(depth)
    }
}

/// Lays the tickets out for a body of `body_rows` lines.
pub fn layout(input: &GraphInput, body_rows: usize) -> Result<Layout, LayoutError> {
    let body_rows = body_rows.max(1);
    let count = input.tickets.len();
    let ids: Vec<&str> = input.tickets.iter().map(|t| t.id.as_str()).collect();
    let index: BTreeMap<&str, usize> = ids.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    // A blocker outside the programme is not in the index and is ignored.
    let blockers: Vec<Vec<usize>> = input
        .tickets
        .iter()
        .map(|ticket| {
            let mut found: Vec<usize> = ticket
                .blocked_by
                .iter()
                .filter_map(|id| index.get(id.as_str()).copied())
                .collect();
            found.sort_unstable();
            found.dedup();
            found
        })
        .collect();
    let mut walk = DepthWalk::new(&ids, &blockers);
    let mut depths = Vec::with_capacity(count);
    for at in 0..count {
        depths.push(walk.visit(at)?);
    }

    let mut by_depth: Vec<Vec<usize>> = vec![Vec::new(); depths.iter().max().map_or(0, |d| d + 1)];
    let mut in_id_order: Vec<usize> = (0..count).collect();
    in_id_order.sort_by_key(|&i| id_order(ids[i]));
    for i in in_id_order {
        by_depth[depths[i]].push(i);
    }
    let mut placed = vec![Placed::default(); count];
    let mut columns = 0;
    for (depth, members) in by_depth.iter().enumerate() {
        for (position, &i) in members.iter().enumerate() {
            placed[i] = Placed {
                depth,
                column: columns + position / body_rows,
                row: position % body_rows,
            };
        }
        columns += members.len().div_ceil(body_rows);
    }

    let mut lanes: Vec<Vec<Lane>> = vec![Vec::new(); columns.saturating_sub(1)];
    let mut marks: Vec<Vec<String>> = vec![Vec::new(); count];
    let mut targets: Vec<usize> = (0..count).collect();
    targets.sort_by_key(|&i| (placed[i].column, placed[i].row));
    for target in targets {
        let mut drawn = Vec::new();
        for &source in &blockers[target] {
            let adjacent = placed[source].depth + 1 == placed[target].depth
                && placed[source].column + 1 == placed[target].column;
            if adjacent {
                drawn.push(source);
            } else {
                marks[target].push(short_id(ids[source]).to_string());
            }
        }
        if drawn.is_empty() {
            continue;
        }
        let gutter = placed[target].column - 1;
        if lanes[gutter].len() < MAX_LANES {
            lanes[gutter].push(Lane {
                target,
                sources: drawn,
            });
        } else {
            marks[target].extend(drawn.iter().map(|&s| short_id(ids[s]).to_string()));
        }
    }
    Ok(Layout {
        placed,
        columns,
        lanes,
        marks,
    })
}

/// Which ticket the window follows and where its left edge goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Focus {
    pub anchor: Option<usize>,
    pub left: usize,
}

impl Layout {
    /// The window over `visible` columns. The anchor is the leftmost worked
    /// ticket by graph position (column, then row), else the leftmost ready
    /// one. When every worked ticket fits, the window centres the span that
    /// covers them; otherwise its left edge is one column before the anchor,
    /// unless that would push a worked ticket out, and it runs on from there.
    pub fn focus(&self, input: &GraphInput, visible: usize) -> Focus {
        let visible = visible.max(1);
        let position = |i: &usize| (self.placed[*i].column, self.placed[*i].row);
        let with_state = |want: fn(NodeState) -> bool| {
            let mut found: Vec<usize> = (0..input.tickets.len())
                .filter(|&i| want(input.state_of(&input.tickets[i])))
                .collect();
            found.sort_by_key(position);
            found
        };
        let worked = with_state(|s| matches!(s, NodeState::Worked { .. }));
        let followed = if worked.is_empty() {
            with_state(|s| matches!(s, NodeState::Ready))
                .into_iter()
                .take(1)
                .collect()
        } else {
            worked
        };
        let Some(&anchor) = followed.first() else {
            return Focus {
                anchor: None,
                left: 0,
            };
        };
        let columns: Vec<usize> = followed.iter().map(|&i| self.placed[i].column).collect();
        let first = columns[0];
        let last = columns[columns.len() - 1];
        let span = last - first + 1;
        let left = if span <= visible {
            first.saturating_sub((visible - span) / 2)
        } else {
            let inside = |from: usize| {
                columns
                    .iter()
                    .filter(|&&c| c >= from && c < from + visible)
                    .count()
            };
            if first >= 1 && visible >= 2 && inside(first - 1) == inside(first) {
                first - 1
            } else {
                first
            }
        };
        Focus {
            anchor: Some(anchor),
            left: left.min(self.columns.saturating_sub(visible)),
        }
    }
}

/// How a cell is drawn; the plain-text frame ignores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Plain,
    Bold,
    Cyan,
    Yellow,
    Dim,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub style: Style,
}

/// The glyphs a frame is drawn with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlyphSet {
    Unicode,
    Ascii,
}

const UP: u8 = 1;
const DOWN: u8 = 2;
const LEFT: u8 = 4;
const RIGHT: u8 = 8;

impl GlyphSet {
    fn status(self, state: NodeState) -> char {
        match (self, state) {
            (Self::Unicode, NodeState::Worked { .. }) => '●',
            (Self::Unicode, NodeState::Ready) => '◆',
            (Self::Unicode, NodeState::Held) => '◐',
            (Self::Unicode, NodeState::Blocked) => '·',
            (Self::Unicode, NodeState::Closed) => '✓',
            (Self::Unicode, NodeState::OutOfScope) => '×',
            (Self::Ascii, NodeState::Worked { .. }) => '*',
            (Self::Ascii, NodeState::Ready) => '+',
            (Self::Ascii, NodeState::Held) => '~',
            (Self::Ascii, NodeState::Blocked) => '.',
            (Self::Ascii, NodeState::Closed) => 'v',
            (Self::Ascii, NodeState::OutOfScope) => 'x',
        }
    }

    /// Also the mark of an edge that is not drawn.
    fn left(self) -> char {
        match self {
            Self::Unicode => '◂',
            Self::Ascii => '<',
        }
    }

    fn right(self) -> char {
        match self {
            Self::Unicode => '▸',
            Self::Ascii => '>',
        }
    }

    fn ellipsis(self) -> char {
        match self {
            Self::Unicode => '…',
            Self::Ascii => '.',
        }
    }

    fn edge(self, mask: u8) -> char {
        let vertical = mask & (UP | DOWN) != 0;
        let horizontal = mask & (LEFT | RIGHT) != 0;
        match (self, vertical, horizontal) {
            (_, false, false) => ' ',
            (Self::Unicode, false, true) => '─',
            (Self::Unicode, true, false) => '│',
            (Self::Ascii, false, true) => '-',
            (Self::Ascii, true, false) => '|',
            (Self::Ascii, true, true) => '+',
            (Self::Unicode, true, true) => match mask {
                m if m == UP | RIGHT => '└',
                m if m == DOWN | RIGHT => '┌',
                m if m == UP | LEFT => '┘',
                m if m == DOWN | LEFT => '┐',
                m if m == UP | DOWN | RIGHT => '├',
                m if m == UP | DOWN | LEFT => '┤',
                m if m == DOWN | LEFT | RIGHT => '┬',
                m if m == UP | LEFT | RIGHT => '┴',
                _ => '┼',
            },
        }
    }

    fn scroll_keys(self) -> &'static str {
        match self {
            Self::Unicode => "←→ scroll  f follow  q quit",
            Self::Ascii => "<> scroll  f follow  q quit",
        }
    }
}

/// A frame: rows of cells, none wider than the pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub rows: Vec<Vec<Cell>>,
}

impl Frame {
    /// The frame as text, one string per row, trailing blanks dropped.
    pub fn lines(&self) -> Vec<String> {
        self.rows
            .iter()
            .map(|row| {
                let text: String = row.iter().map(|cell| cell.ch).collect();
                text.trim_end().to_string()
            })
            .collect()
    }

    pub fn to_text(&self) -> String {
        self.lines().join("\n")
    }
}

fn cells(text: &str, style: Style) -> Vec<Cell> {
    text.chars().map(|ch| Cell { ch, style }).collect()
}

fn blank(count: usize) -> Vec<Cell> {
    vec![
        Cell {
            ch: ' ',
            style: Style::Plain
        };
        count
    ]
}

/// `text`, cut to `max` characters with the ellipsis as the last one.
fn cut(text: &str, max: usize, glyphs: GlyphSet) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let kept: String = text.chars().take(max.saturating_sub(1)).collect();
    if max == 0 {
        kept
    } else {
        format!("{kept}{}", glyphs.ellipsis())
    }
}

fn style_of(state: NodeState) -> Style {
    match state {
        NodeState::Worked { .. } => Style::Bold,
        NodeState::Ready => Style::Cyan,
        NodeState::Held => Style::Yellow,
        NodeState::Blocked => Style::Plain,
        NodeState::Closed | NodeState::OutOfScope => Style::Dim,
    }
}

/// One node: glyph, short id, the ids of undrawn blockers, the name, and
/// for a worked ticket its age at the right edge. The name is cut first.
fn node_cells(
    ticket: &GraphTicket,
    state: NodeState,
    marks: &[String],
    glyphs: GlyphSet,
) -> Vec<Cell> {
    let mut head = format!("{} {} ", glyphs.status(state), short_id(&ticket.id));
    if !marks.is_empty() {
        head.push(glyphs.left());
        // Two ids at most, then a count, so the name keeps room to be read.
        head.push_str(&marks[..marks.len().min(MARKS_SHOWN)].join(","));
        if marks.len() > MARKS_SHOWN {
            head.push_str(&format!("+{}", marks.len() - MARKS_SHOWN));
        }
        head.push(' ');
    }
    let age = match state {
        NodeState::Worked { age_secs } => Some(format_age(age_secs)),
        NodeState::Ready
        | NodeState::Held
        | NodeState::Blocked
        | NodeState::Closed
        | NodeState::OutOfScope => None,
    };
    let reserved = age.as_ref().map_or(0, |a| a.chars().count() + 1);
    let room = NODE_CONTENT
        .saturating_sub(head.chars().count())
        .saturating_sub(reserved);
    let mut text = format!("{head}{}", cut(&ticket.name, room, glyphs));
    if let Some(age) = age {
        let used = text.chars().count();
        let gap = NODE_CONTENT.saturating_sub(used + age.chars().count());
        text.push_str(&" ".repeat(gap.max(1)));
        text.push_str(&age);
    }
    let mut out = cells(&cut_hard(&text, NODE_CONTENT), style_of(state));
    out.resize(
        NODE_WIDTH,
        Cell {
            ch: ' ',
            style: Style::Plain,
        },
    );
    out
}

fn cut_hard(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// The edge bits of a horizontal run from `from` to `to`, to merge into a row.
fn hline(from: usize, to: usize) -> [u8; GUTTER_WIDTH] {
    let mut run = [0u8; GUTTER_WIDTH];
    for (at, bits) in run.iter_mut().enumerate().take(to + 1).skip(from) {
        if at > from {
            *bits |= LEFT;
        }
        if at < to {
            *bits |= RIGHT;
        }
    }
    run
}

/// `row` with the bits of `run` added.
fn merged(row: [u8; GUTTER_WIDTH], run: [u8; GUTTER_WIDTH]) -> [u8; GUTTER_WIDTH] {
    std::array::from_fn(|at| row[at] | run[at])
}

/// The edge bits of one gutter, a row per body line.
fn gutter_masks(lanes: &[Lane], placed: &[Placed], rows: usize) -> Vec<[u8; GUTTER_WIDTH]> {
    let mut grid = vec![[0u8; GUTTER_WIDTH]; rows];
    for (lane_at, lane) in lanes.iter().enumerate() {
        let x = 1 + lane_at;
        let target_row = placed[lane.target].row;
        let mut low = target_row;
        let mut high = target_row;
        for &source in &lane.sources {
            let row = placed[source].row;
            grid[row] = merged(grid[row], hline(0, x));
            grid[row][x] |= LEFT;
            low = low.min(row);
            high = high.max(row);
        }
        grid[target_row] = merged(grid[target_row], hline(x, GUTTER_WIDTH - 2));
        for (row, bits) in grid.iter_mut().enumerate().take(high + 1).skip(low) {
            if row > low {
                bits[x] |= UP;
            }
            if row < high {
                bits[x] |= DOWN;
            }
        }
    }
    grid
}

fn visible_columns(width: usize) -> usize {
    ((width + GUTTER_WIDTH) / (NODE_WIDTH + GUTTER_WIDTH)).max(1)
}

fn too_small(width: usize, height: usize) -> Frame {
    let text = format!("map needs {MIN_WIDTH}x{MIN_HEIGHT}; pane is {width}x{height}");
    Frame {
        rows: vec![cells(&cut_hard(&text, width), Style::Plain)],
    }
}

/// Where a frame is shown: printed once, or kept on a live screen. Only the
/// live header says `idle`, since a printed frame is a snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    Printed,
    Live,
}

/// Whether the window follows the worked tickets or was moved by hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Follow {
    Following,
    Free,
}

fn header(
    input: &GraphInput,
    width: usize,
    glyphs: GlyphSet,
    follow: Follow,
    surface: Surface,
) -> Vec<Cell> {
    let mut working = 0;
    let mut ready = 0;
    let mut held = 0;
    let mut closed = 0;
    for ticket in &input.tickets {
        match input.state_of(ticket) {
            NodeState::Worked { .. } => working += 1,
            NodeState::Ready => ready += 1,
            NodeState::Held => held += 1,
            NodeState::Closed => closed += 1,
            NodeState::Blocked | NodeState::OutOfScope => {}
        }
    }
    let mut text = input.slug.clone();
    if input.paused {
        text.push_str(" paused");
    }
    if working == 0 && surface == Surface::Live {
        text.push_str(" idle");
    }
    text.push_str(&format!(
        " {}{working} working {}{ready} ready",
        glyphs.status(NodeState::Worked { age_secs: 0 }),
        glyphs.status(NodeState::Ready),
    ));
    if held > 0 {
        text.push_str(&format!(" {}{held} held", glyphs.status(NodeState::Held)));
    }
    text.push_str(&format!(
        " {}{closed} closed",
        glyphs.status(NodeState::Closed)
    ));
    if follow == Follow::Free {
        text.push_str(match glyphs {
            GlyphSet::Unicode => " free · f to follow",
            GlyphSet::Ascii => " free - f to follow",
        });
    }
    let room = width.saturating_sub(KEYS_HINT.len());
    let mut row = cells(&cut(&text, room, glyphs), Style::Bold);
    row.extend(cells(KEYS_HINT, Style::Dim));
    row
}

fn hidden_line(
    width: usize,
    left: (usize, usize),
    right: (usize, usize),
    glyphs: GlyphSet,
) -> Vec<Cell> {
    let worked = glyphs.status(NodeState::Worked { age_secs: 0 });
    let side = |(columns, hidden_worked): (usize, usize)| {
        if columns == 0 && hidden_worked == 0 {
            return None;
        }
        let tail = if hidden_worked > 0 {
            format!(" {worked}{hidden_worked}")
        } else {
            String::new()
        };
        Some((columns, tail))
    };
    let left_text = side(left)
        .map(|(n, tail)| format!("{} {n}{tail}", glyphs.left()))
        .unwrap_or_default();
    let right_text = side(right)
        .map(|(n, tail)| format!("{n} {}{tail}", glyphs.right()))
        .unwrap_or_default();
    let gap = width.saturating_sub(left_text.chars().count() + right_text.chars().count());
    let line = format!("{left_text}{}{right_text}", " ".repeat(gap));
    cells(&cut_hard(&line, width), Style::Dim)
}

/// Where a frame's window sits: its left column, the columns of the whole
/// graph and how many fit the pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub left: usize,
    pub columns: usize,
    pub visible: usize,
}

impl Window {
    /// The leftmost column a window may start at.
    pub fn last_left(&self) -> usize {
        self.columns.saturating_sub(self.visible)
    }
}

/// The frame for a pane of `width` x `height`, following the worked tickets.
pub fn frame(
    input: &GraphInput,
    width: usize,
    height: usize,
    glyphs: GlyphSet,
) -> Result<Frame, LayoutError> {
    frame_scrolled(input, width, height, glyphs, None, Surface::Printed).map(|(frame, _)| frame)
}

/// The frame with its window at `scroll` (a free view, the header says so),
/// or following the worked tickets when `scroll` is `None`. The window it
/// drew is returned beside it; a too-small pane has none.
pub fn frame_scrolled(
    input: &GraphInput,
    width: usize,
    height: usize,
    glyphs: GlyphSet,
    scroll: Option<usize>,
    surface: Surface,
) -> Result<(Frame, Option<Window>), LayoutError> {
    if width < MIN_WIDTH || height < MIN_HEIGHT {
        return Ok((too_small(width, height), None));
    }
    let footer = height >= FOOTER_MIN_HEIGHT;
    let body_rows = height - 2 - usize::from(footer);
    let laid = layout(input, body_rows)?;
    let visible = visible_columns(width);
    let focus = laid.focus(input, visible);
    let first = scroll
        .map(|left| left.min(laid.columns.saturating_sub(visible)))
        .unwrap_or(focus.left);
    let end = (first + visible).min(laid.columns);

    let mut grid: Vec<Vec<Option<usize>>> = vec![vec![None; body_rows]; laid.columns];
    for (i, spot) in laid.placed.iter().enumerate() {
        grid[spot.column][spot.row] = Some(i);
    }
    let masks: Vec<Vec<[u8; GUTTER_WIDTH]>> = (first..end.saturating_sub(1))
        .map(|c| gutter_masks(&laid.lanes[c], &laid.placed, body_rows))
        .collect();

    let mut rows = vec![header(
        input,
        width,
        glyphs,
        if scroll.is_some() {
            Follow::Free
        } else {
            Follow::Following
        },
        surface,
    )];
    for row in 0..body_rows {
        let mut line = Vec::new();
        for column in first..end {
            match grid[column][row] {
                Some(i) => {
                    let ticket = &input.tickets[i];
                    line.extend(node_cells(
                        ticket,
                        input.state_of(ticket),
                        &laid.marks[i],
                        glyphs,
                    ));
                }
                None => line.extend(blank(NODE_WIDTH)),
            }
            if column + 1 < end {
                for bits in masks[column - first][row] {
                    line.push(Cell {
                        ch: glyphs.edge(bits),
                        style: Style::Plain,
                    });
                }
            }
        }
        line.truncate(width);
        rows.push(line);
    }

    let hidden_worked = |range: std::ops::Range<usize>| {
        input
            .tickets
            .iter()
            .enumerate()
            .filter(|(i, t)| {
                matches!(input.state_of(t), NodeState::Worked { .. })
                    && range.contains(&laid.placed[*i].column)
            })
            .count()
    };
    rows.push(hidden_line(
        width,
        (first, hidden_worked(0..first)),
        (
            laid.columns - end,
            hidden_worked(end..laid.columns.max(end)),
        ),
        glyphs,
    ));
    if footer {
        rows.push(cells(&cut_hard(glyphs.scroll_keys(), width), Style::Dim));
    }
    let window = Window {
        left: first,
        columns: laid.columns,
        visible,
    };
    Ok((Frame { rows }, Some(window)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_order_by_their_number_not_their_text() {
        let mut ids = vec!["f105-a", "f12-b", "f11-c", "t2", "f9"];
        ids.sort_by_key(|id| id_order(id));
        assert_eq!(ids, ["f9", "f11-c", "f12-b", "f105-a", "t2"]);
    }

    #[test]
    fn the_short_id_is_the_numbered_segment() {
        assert_eq!(short_id("t02-claims-and-release"), "t02");
        assert_eq!(short_id("an-t71-bot-tokens-out-of-agent-reach"), "t71");
        assert_eq!(short_id("f9"), "f9");
        assert_eq!(short_id("handoff-drained"), "handoff");
    }

    #[test]
    fn a_shared_id_prefix_is_not_what_the_node_and_its_marks_show() {
        let input = input(vec![
            ticket("an-t01-a", NodeState::Closed, &[]),
            ticket("an-t02-b", NodeState::Closed, &["an-t01-a"]),
            ticket("an-t03-c", NodeState::Ready, &["an-t01-a", "an-t02-b"]),
        ]);
        let shown = text(&input, 100, 12, GlyphSet::Unicode);
        assert!(shown.contains("t03 "), "{shown}");
        assert!(shown.contains("t01"), "{shown}");
        assert!(!shown.contains(" an "), "{shown}");
    }

    #[test]
    fn a_long_mark_list_names_two_and_counts_the_rest() {
        let marks: Vec<String> = ["t110", "t111", "t112", "t113"]
            .iter()
            .map(|m| (*m).to_string())
            .collect();
        let node = node_cells(
            &ticket("t115", NodeState::Closed, &[]),
            NodeState::Closed,
            &marks,
            GlyphSet::Unicode,
        );
        let shown: String = node.iter().map(|c| c.ch).collect();
        assert!(shown.starts_with("✓ t115 ◂t110,t111+2 na"), "{shown}");
    }

    const WORKED: NodeState = NodeState::Worked { age_secs: 840 };

    fn ticket(id: &str, state: NodeState, blocked_by: &[&str]) -> GraphTicket {
        GraphTicket {
            id: id.to_string(),
            name: format!("name of {id}"),
            state,
            blocked_by: blocked_by.iter().map(|b| (*b).to_string()).collect(),
        }
    }

    fn input(tickets: Vec<GraphTicket>) -> GraphInput {
        GraphInput {
            slug: "demo".to_string(),
            paused: false,
            tickets,
        }
    }

    /// A chain c0 <- c1 <- ... of `length` tickets; `states` overrides.
    fn chain(length: usize, states: &[(usize, NodeState)]) -> GraphInput {
        let tickets = (0..length)
            .map(|i| {
                let state = states
                    .iter()
                    .find(|(at, _)| *at == i)
                    .map_or(NodeState::Blocked, |(_, s)| *s);
                let blocker = format!("c{}", i.saturating_sub(1));
                if i == 0 {
                    ticket("c0", state, &[])
                } else {
                    ticket(&format!("c{i}"), state, &[blocker.as_str()])
                }
            })
            .collect();
        input(tickets)
    }

    fn text(input: &GraphInput, width: usize, height: usize, glyphs: GlyphSet) -> String {
        frame(input, width, height, glyphs)
            .expect("lays out")
            .to_text()
    }

    #[test]
    fn a_chain_deepens_one_column_per_link() {
        let laid = layout(&chain(3, &[]), 9).expect("lays out");
        let depths: Vec<usize> = laid.placed.iter().map(|p| p.depth).collect();
        let columns: Vec<usize> = laid.placed.iter().map(|p| p.column).collect();
        assert_eq!(depths, [0, 1, 2]);
        assert_eq!(columns, [0, 1, 2]);
    }

    #[test]
    fn a_diamond_puts_the_join_one_past_the_longest_path() {
        let g = input(vec![
            ticket("a", NodeState::Closed, &[]),
            ticket("b", NodeState::Blocked, &["a"]),
            ticket("c", NodeState::Blocked, &["a"]),
            ticket("d", NodeState::Blocked, &["b", "c"]),
        ]);
        let laid = layout(&g, 9).expect("lays out");
        let at: Vec<(usize, usize, usize)> = laid
            .placed
            .iter()
            .map(|p| (p.depth, p.column, p.row))
            .collect();
        assert_eq!(at, [(0, 0, 0), (1, 1, 0), (1, 1, 1), (2, 2, 0)]);
    }

    #[test]
    fn a_blocker_in_another_programme_is_ignored() {
        let g = input(vec![ticket("a", NodeState::Ready, &["elsewhere-t9"])]);
        let laid = layout(&g, 9).expect("lays out");
        assert_eq!(laid.placed[0].depth, 0);
        assert!(laid.marks[0].is_empty());
    }

    #[test]
    fn a_self_cycle_is_an_error_naming_the_ticket() {
        let g = input(vec![ticket("t7", NodeState::Blocked, &["t7"])]);
        let error = layout(&g, 9).expect_err("cycle");
        assert_eq!(error, LayoutError::Cycle(vec!["t7".to_string()]));
        assert!(error.to_string().contains("t7"));
    }

    #[test]
    fn a_two_ticket_cycle_names_both_tickets() {
        let g = input(vec![
            ticket("a", NodeState::Ready, &[]),
            ticket("b", NodeState::Blocked, &["c", "a"]),
            ticket("c", NodeState::Blocked, &["b"]),
        ]);
        let error = layout(&g, 9).expect_err("cycle");
        assert_eq!(
            error,
            LayoutError::Cycle(vec!["b".to_string(), "c".to_string()])
        );
        assert!(frame(&g, 100, 12, GlyphSet::Unicode).is_err());
    }

    #[test]
    fn a_tall_column_spills_into_sub_columns_of_one_depth() {
        let g = input(
            ["a", "b", "c", "d", "e"]
                .map(|id| ticket(id, NodeState::Ready, &[]))
                .to_vec(),
        );
        let laid = layout(&g, 2).expect("lays out");
        let at: Vec<(usize, usize, usize)> = laid
            .placed
            .iter()
            .map(|p| (p.depth, p.column, p.row))
            .collect();
        assert_eq!(at, [(0, 0, 0), (0, 0, 1), (0, 1, 0), (0, 1, 1), (0, 2, 0)]);
        assert_eq!(laid.columns, 3);
    }

    #[test]
    fn a_skip_edge_becomes_a_mark_and_an_adjacent_edge_is_drawn() {
        let g = input(vec![
            ticket("a", NodeState::Closed, &[]),
            ticket("b", NodeState::Closed, &["a"]),
            ticket("c-long-slug", NodeState::Ready, &["a", "b"]),
        ]);
        let laid = layout(&g, 9).expect("lays out");
        assert_eq!(laid.marks[2], ["a"]);
        assert_eq!(laid.lanes[1].len(), 1);
        assert_eq!(laid.lanes[1][0].sources, [1]);
        assert!(text(&g, 100, 12, GlyphSet::Unicode).contains("◂a name of c-long-…"));
    }

    #[test]
    fn an_edge_across_a_spilled_sub_column_becomes_a_mark() {
        let mut tickets: Vec<GraphTicket> = ["a", "b", "c"]
            .map(|id| ticket(id, NodeState::Closed, &[]))
            .to_vec();
        tickets.push(ticket("z", NodeState::Ready, &["a"]));
        let laid = layout(&input(tickets), 2).expect("lays out");
        // a, b sit in column 0 and c in column 1 (same depth); z is in column 2.
        assert_eq!(laid.marks[3], ["a"]);
        assert!(laid.lanes.iter().all(Vec::is_empty));
    }

    #[test]
    fn a_fifth_lane_overflows_into_marks() {
        let mut tickets = Vec::new();
        for i in 0..5 {
            tickets.push(ticket(&format!("s{i}"), NodeState::Closed, &[]));
        }
        for i in 0..5 {
            tickets.push(ticket(
                &format!("x{i}"),
                NodeState::Ready,
                &[format!("s{i}").as_str()],
            ));
        }
        let laid = layout(&input(tickets), 9).expect("lays out");
        assert_eq!(laid.lanes[0].len(), MAX_LANES);
        assert_eq!(laid.marks[9], ["s4"]);
        assert!(laid.marks[5..9].iter().all(Vec::is_empty));
    }

    #[test]
    fn a_shared_target_draws_one_lane_with_a_junction() {
        let g = input(vec![
            ticket("a", NodeState::Closed, &[]),
            ticket("b", NodeState::Closed, &[]),
            ticket("c", NodeState::Ready, &["a", "b"]),
        ]);
        let laid = layout(&g, 9).expect("lays out");
        let masks = gutter_masks(&laid.lanes[0], &laid.placed, 2);
        let row = |r: usize| -> String {
            masks[r]
                .iter()
                .map(|&m| GlyphSet::Unicode.edge(m))
                .collect()
        };
        assert_eq!(row(0), "─┬──── ");
        assert_eq!(row(1), "─┘     ");
        let ascii: String = masks[0].iter().map(|&m| GlyphSet::Ascii.edge(m)).collect();
        assert_eq!(ascii, "-+---- ");
    }

    #[test]
    fn two_worked_tickets_that_fit_are_centred_as_a_span() {
        let g = chain(6, &[(1, WORKED), (2, WORKED)]);
        let laid = layout(&g, 9).expect("lays out");
        let focus = laid.focus(&g, 3);
        assert_eq!(focus.anchor, Some(1));
        assert_eq!(focus.left, 1);
        let g = chain(6, &[(2, WORKED), (3, WORKED)]);
        let focus = layout(&g, 9).expect("lays out").focus(&g, 4);
        assert_eq!((focus.anchor, focus.left), (Some(2), 1));
    }

    #[test]
    fn worked_tickets_that_do_not_fit_anchor_on_the_leftmost() {
        let g = chain(8, &[(3, WORKED), (7, WORKED)]);
        let laid = layout(&g, 9).expect("lays out");
        let focus = laid.focus(&g, 3);
        assert_eq!(focus.anchor, Some(3));
        // the predecessor column displaces no worked node
        assert_eq!(focus.left, 2);
        let g = chain(8, &[(3, WORKED), (4, WORKED), (5, WORKED), (7, WORKED)]);
        let focus = layout(&g, 9).expect("lays out").focus(&g, 3);
        // c5 would leave the window with the predecessor column
        assert_eq!((focus.anchor, focus.left), (Some(3), 3));
    }

    #[test]
    fn at_width_forty_the_anchor_node_is_whole() {
        let g = chain(6, &[(2, WORKED), (4, WORKED)]);
        let out = text(&g, 40, 12, GlyphSet::Unicode);
        assert!(out.contains("● c2 name of c2     14m"), "{out}");
        assert!(!out.contains("c1"), "no predecessor at one column: {out}");
    }

    #[test]
    fn a_ticket_held_with_no_live_session_is_never_focused() {
        let g = chain(4, &[(1, NodeState::Held), (3, NodeState::Ready)]);
        let laid = layout(&g, 9).expect("lays out");
        assert_eq!(laid.focus(&g, 2).anchor, Some(3));
        let out = text(&g, 100, 12, GlyphSet::Unicode);
        assert!(out.contains("◐ c1"), "{out}");
    }

    #[test]
    fn with_no_worked_ticket_the_leftmost_ready_one_is_the_anchor() {
        let g = chain(6, &[(4, NodeState::Ready), (2, NodeState::Ready)]);
        let laid = layout(&g, 9).expect("lays out");
        let focus = laid.focus(&g, 2);
        assert_eq!((focus.anchor, focus.left), (Some(2), 2));
        let none = chain(3, &[]);
        let focus = layout(&none, 9).expect("lays out").focus(&none, 2);
        assert_eq!((focus.anchor, focus.left), (None, 0));
    }

    #[test]
    fn hidden_counts_include_hidden_worked_tickets() {
        let g = chain(8, &[(1, WORKED), (6, WORKED), (2, NodeState::Closed)]);
        let out = text(&g, 100, 12, GlyphSet::Unicode);
        let counts = out.lines().rev().nth(1).expect("counts line");
        assert!(counts.ends_with("5 ▸ ●1"), "{out}");
        assert!(!counts.contains('◂'), "{out}");
        let far = chain(8, &[(0, WORKED), (7, WORKED)]);
        let shifted = text(&far, 100, 12, GlyphSet::Ascii);
        assert!(shifted.contains("5 > *1"), "{shifted}");
    }

    #[test]
    fn the_left_count_shows_columns_and_worked_tickets_it_hides() {
        // worked c5, c6 span 2 fit in 3; c1 stays worked but is hidden left.
        let g = chain(7, &[(5, WORKED), (6, WORKED)]);
        let out = text(&g, 100, 12, GlyphSet::Unicode);
        let counts = out.lines().rev().nth(1).expect("counts line");
        assert!(counts.starts_with("◂ 4"), "{out}");
    }

    #[test]
    fn the_header_counts_tickets_by_state() {
        let g = input(vec![
            ticket("a", NodeState::Closed, &[]),
            ticket("b", NodeState::Closed, &[]),
            ticket("c", WORKED, &[]),
            ticket("d", NodeState::Ready, &[]),
            ticket("e", NodeState::Held, &[]),
            ticket("f", NodeState::OutOfScope, &[]),
        ]);
        let out = text(&g, 100, 12, GlyphSet::Unicode);
        assert_eq!(
            out.lines().next(),
            Some("demo ●1 working ◆1 ready ◐1 held ✓2 closed ? keys")
        );
        let mut paused = g;
        paused.paused = true;
        let out = text(&paused, 100, 12, GlyphSet::Unicode);
        assert_eq!(
            out.lines().next(),
            Some("demo paused ●1 working ◆0 ready ◐1 held ✓2 closed ? keys")
        );
        assert!(!out.contains('◆') || out.matches('◆').count() == 1);
    }

    #[test]
    fn a_long_name_is_cut_with_an_ellipsis_and_the_age_is_kept() {
        let mut long = ticket("t12-pause", WORKED, &[]);
        long.name = "pause one programme without stopping the others".to_string();
        let g = input(vec![long]);
        let out = text(&g, 100, 12, GlyphSet::Unicode);
        let row = out.lines().nth(1).expect("node row");
        assert_eq!(row, "● t12 pause one pr… 14m");
        assert_eq!(row.chars().count(), 23);
        let ascii = text(&g, 100, 12, GlyphSet::Ascii);
        assert_eq!(ascii.lines().nth(1), Some("* t12 pause one pr. 14m"));
    }

    #[test]
    fn both_glyph_sets_draw_every_state() {
        let g = input(vec![
            ticket("a", NodeState::Closed, &[]),
            ticket("b", NodeState::OutOfScope, &[]),
            ticket("c", WORKED, &["a"]),
            ticket("d", NodeState::Ready, &["a"]),
            ticket("e", NodeState::Held, &["a"]),
            ticket("f", NodeState::Blocked, &["c"]),
        ]);
        let unicode = text(&g, 100, 12, GlyphSet::Unicode);
        for glyph in ['✓', '×', '●', '◆', '◐', '·'] {
            assert!(unicode.contains(glyph), "{glyph}: {unicode}");
        }
        let ascii = text(&g, 100, 12, GlyphSet::Ascii);
        assert!(ascii.is_ascii(), "{ascii}");
        for glyph in ['v', 'x', '*', '+', '~'] {
            assert!(ascii.contains(glyph), "{glyph}: {ascii}");
        }
        let marked = input(vec![
            ticket("a", NodeState::Closed, &[]),
            ticket("b", NodeState::Closed, &["a"]),
            ticket("c", NodeState::Ready, &["a", "b"]),
        ]);
        assert!(text(&marked, 100, 12, GlyphSet::Ascii).contains("<a name of c"));
    }

    #[test]
    fn a_pane_below_forty_by_six_is_one_line() {
        let g = chain(3, &[]);
        let out = text(&g, 39, 12, GlyphSet::Unicode);
        assert_eq!(out, "map needs 40x6; pane is 39x12");
        assert_eq!(
            text(&g, 80, 5, GlyphSet::Unicode),
            "map needs 40x6; pane is 80x5"
        );
        assert_eq!(text(&g, 10, 2, GlyphSet::Unicode), "map needs");
        assert!(text(&g, 40, 6, GlyphSet::Unicode).lines().count() > 1);
    }

    #[test]
    fn no_line_is_wider_than_the_pane() {
        let g = chain(8, &[(2, WORKED), (5, WORKED)]);
        for width in 40..130 {
            for height in [6, 7, 8, 12, 24] {
                for glyphs in [GlyphSet::Unicode, GlyphSet::Ascii] {
                    let out = text(&g, width, height, glyphs);
                    for line in out.lines() {
                        assert!(line.chars().count() <= width, "{width}x{height}: {line}");
                    }
                    assert!(out.lines().count() <= height, "{width}x{height}");
                }
            }
        }
    }

    #[test]
    fn the_footer_is_dropped_first_in_a_short_pane() {
        let g = chain(3, &[]);
        assert!(text(&g, 100, 8, GlyphSet::Unicode).ends_with("q quit"));
        assert!(!text(&g, 100, 7, GlyphSet::Unicode).contains("q quit"));
    }
}
