//! The ticket graph of one programme as a fixed-size text frame (f190): a
//! pure calculation from tickets, their states and a pane size to styled
//! cells. Columns are dependency depth, left to right; a column taller than
//! the pane spills into sub-columns, so the graph grows only sideways.
//! Nothing here reads a file, the clock or the terminal.

use std::collections::BTreeMap;

use super::frontier::format_age;
use super::render::{blank, cells, cut};
pub use super::render::{Cell, Frame, GlyphSet, Style};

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
/// The minimap row goes before the footer does.
const MINIMAP_MIN_HEIGHT: usize = 10;
/// The legend line above the footer needs this many rows.
pub const LEGEND_MIN_HEIGHT: usize = FOOTER_MIN_HEIGHT + 1;
/// A closed ticket this many hops or more from open work is far.
const FAR_DISTANCE: usize = 2;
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
    /// The fold rows, when the layout folds far closed tickets.
    pub folds: Vec<Fold>,
    /// For each ticket, the fold row that stands for it, if any.
    pub folded_into: Vec<Option<usize>>,
    /// The first column of the unlinked group, when isolated tickets sit
    /// apart from connected ones.
    pub unlinked_from: Option<usize>,
}

/// One row standing for the far closed tickets of one depth. A folded
/// ticket's [`Placed`] is its fold row's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fold {
    pub placed: Placed,
    /// The folded tickets, in id order.
    pub members: Vec<usize>,
    /// Short ids of the first and last member; not a range.
    pub first: String,
    pub last: String,
}

/// What occupies one slot of a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    Ticket(usize),
    Fold(usize),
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

/// The in-programme blockers of each ticket, as indexes. A blocker outside
/// the programme is not in the index and is ignored.
fn blocker_indexes(input: &GraphInput) -> Vec<Vec<usize>> {
    let index: BTreeMap<&str, usize> = input
        .tickets
        .iter()
        .enumerate()
        .map(|(i, t)| (t.id.as_str(), i))
        .collect();
    input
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
        .collect()
}

fn is_open(state: NodeState) -> bool {
    match state {
        NodeState::Worked { .. } | NodeState::Ready | NodeState::Held | NodeState::Blocked => true,
        NodeState::Closed | NodeState::OutOfScope => false,
    }
}

/// Each ticket's hop distance from the nearest open ticket, over blocker
/// edges taken undirected; `None` when no open ticket is reachable.
fn distances_over(input: &GraphInput, blockers: &[Vec<usize>]) -> Vec<Option<usize>> {
    let count = input.tickets.len();
    let mut neighbours: Vec<Vec<usize>> = vec![Vec::new(); count];
    for (ticket, list) in blockers.iter().enumerate() {
        for &blocker in list {
            neighbours[ticket].push(blocker);
            neighbours[blocker].push(ticket);
        }
    }
    let mut distance: Vec<Option<usize>> = vec![None; count];
    let mut queue = std::collections::VecDeque::new();
    for (i, ticket) in input.tickets.iter().enumerate() {
        if is_open(input.state_of(ticket)) {
            distance[i] = Some(0);
            queue.push_back(i);
        }
    }
    while let Some(at) = queue.pop_front() {
        let next = distance[at].map_or(1, |d| d + 1);
        for &other in &neighbours[at] {
            if distance[other].is_none() {
                distance[other] = Some(next);
                queue.push_back(other);
            }
        }
    }
    distance
}

/// How far a ticket sits from open work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// Open, or closed or out of scope within one hop of open work.
    Near,
    /// Closed or out of scope, two or more hops from open work or
    /// unreachable from it.
    Far,
}

/// Each ticket's [`Reach`]: one breadth-first pass over the blockers.
fn reach_of(input: &GraphInput) -> Vec<Reach> {
    distances_over(input, &blocker_indexes(input))
        .iter()
        .zip(&input.tickets)
        .map(|(distance, ticket)| {
            if !is_open(input.state_of(ticket)) && distance.is_none_or(|d| d >= FAR_DISTANCE) {
                Reach::Far
            } else {
                Reach::Near
            }
        })
        .collect()
}

/// Which tickets have no in-programme blocker and block no one.
fn isolated_of(blockers: &[Vec<usize>]) -> Vec<bool> {
    let mut linked: Vec<bool> = blockers.iter().map(|b| !b.is_empty()).collect();
    for list in blockers {
        for &blocker in list {
            linked[blocker] = true;
        }
    }
    linked.iter().map(|l| !l).collect()
}

/// Whether the graph holds both isolated and connected tickets, which is
/// what sets the isolated ones apart and earns the legend.
fn has_split(input: &GraphInput) -> bool {
    split_of(&isolated_of(&blocker_indexes(input)))
}

/// Whether `isolated` flags both kinds of ticket.
fn split_of(isolated: &[bool]) -> bool {
    isolated.iter().any(|&i| i) && isolated.iter().any(|&i| !i)
}

/// The connected component of each ticket, as the lowest ticket index in it
/// (blockers taken undirected).
fn components_of(blockers: &[Vec<usize>]) -> Vec<usize> {
    fn find(root: &mut [usize], mut at: usize) -> usize {
        while root[at] != at {
            root[at] = root[root[at]];
            at = root[at];
        }
        at
    }
    let mut root: Vec<usize> = (0..blockers.len()).collect();
    for (ticket, list) in blockers.iter().enumerate() {
        for &blocker in list {
            let (a, b) = (find(&mut root, ticket), find(&mut root, blocker));
            root[a.max(b)] = a.min(b);
        }
    }
    (0..blockers.len()).map(|i| find(&mut root, i)).collect()
}

/// Lays every ticket out for a body of `body_rows` lines.
pub fn layout(input: &GraphInput, body_rows: usize) -> Result<Layout, LayoutError> {
    layout_folded(input, body_rows, Folding::Off, &reach_of(input))
}

/// Whether far closed tickets share one row per depth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Folding {
    Off,
    On,
}

/// Lays the tickets out for a body of `body_rows` lines. Depths come from
/// the whole graph; folding only replaces the far closed tickets of a depth
/// (two or more) with one slot at the top of its column. `reach` is
/// [`reach_of`] the same input, computed once per frame by the caller.
fn layout_folded(
    input: &GraphInput,
    body_rows: usize,
    folding: Folding,
    reach: &[Reach],
) -> Result<Layout, LayoutError> {
    let body_rows = body_rows.max(1);
    let count = input.tickets.len();
    let ids: Vec<&str> = input.tickets.iter().map(|t| t.id.as_str()).collect();
    let blockers = blocker_indexes(input);
    let mut walk = DepthWalk::new(&ids, &blockers);
    let mut depths = Vec::with_capacity(count);
    for at in 0..count {
        depths.push(walk.visit(at)?);
    }
    // Only far *closed* tickets fold; a far out-of-scope ticket stays drawn, faint.
    let foldable: Vec<bool> = input
        .tickets
        .iter()
        .zip(reach)
        .map(|(t, r)| *r == Reach::Far && input.state_of(t) == NodeState::Closed)
        .collect();

    // Connected tickets by depth. When connected and isolated tickets both
    // exist, the isolated ones leave the depth columns for a group of their
    // own after the last of them.
    let isolated = isolated_of(&blockers);
    let split = split_of(&isolated);
    let component = components_of(&blockers);
    let mut groups: Vec<Vec<usize>> = vec![Vec::new(); depths.iter().max().map_or(0, |d| d + 1)];
    let mut unlinked: Vec<usize> = Vec::new();
    let mut in_id_order: Vec<usize> = (0..count).collect();
    in_id_order.sort_by_key(|&i| id_order(ids[i]));
    // The lowest id of each component orders the chains within a depth.
    let mut rank: BTreeMap<usize, usize> = BTreeMap::new();
    for &i in &in_id_order {
        let next = rank.len();
        rank.entry(component[i]).or_insert(next);
    }
    in_id_order.sort_by_key(|&i| (rank[&component[i]], id_order(ids[i])));
    for i in in_id_order {
        if split && isolated[i] {
            unlinked.push(i);
        } else {
            groups[depths[i]].push(i);
        }
    }
    unlinked.sort_by_key(|&i| id_order(ids[i]));
    let mut by_depth: Vec<(usize, Vec<usize>)> = groups.into_iter().enumerate().collect();
    let unlinked_at = by_depth.len();
    if split {
        by_depth.push((0, unlinked));
    }
    let mut unlinked_from = None;
    let mut placed = vec![Placed::default(); count];
    let mut folds: Vec<Fold> = Vec::new();
    let mut folded_into: Vec<Option<usize>> = vec![None; count];
    let mut columns = 0;
    for (group, (depth, members)) in by_depth.iter().enumerate() {
        let depth = *depth;
        if split && group == unlinked_at {
            unlinked_from = Some(columns);
        }
        let (folded, kept): (Vec<usize>, Vec<usize>) = members
            .iter()
            .partition(|&&i| folding == Folding::On && foldable[i]);
        let mut slots: Vec<Slot> = Vec::new();
        if folded.len() >= 2 {
            slots.push(Slot::Fold(folds.len()));
            let first = short_id(ids[folded[0]]).to_string();
            let last = short_id(ids[folded[folded.len() - 1]]).to_string();
            let at = Placed {
                depth,
                column: columns,
                row: 0,
            };
            for &i in &folded {
                placed[i] = at;
                folded_into[i] = Some(folds.len());
            }
            folds.push(Fold {
                placed: at,
                members: folded,
                first,
                last,
            });
            slots.extend(kept.iter().map(|&i| Slot::Ticket(i)));
        } else {
            slots.extend(members.iter().map(|&i| Slot::Ticket(i)));
        }
        for (position, slot) in slots.iter().enumerate() {
            if let Slot::Ticket(i) = slot {
                placed[*i] = Placed {
                    depth,
                    column: columns + position / body_rows,
                    row: position % body_rows,
                };
            }
        }
        columns += slots.len().div_ceil(body_rows);
    }

    let mut lanes: Vec<Vec<Lane>> = vec![Vec::new(); columns.saturating_sub(1)];
    let mut marks: Vec<Vec<String>> = vec![Vec::new(); count];
    let mut targets: Vec<usize> = (0..count).filter(|&i| folded_into[i].is_none()).collect();
    targets.sort_by_key(|&i| (placed[i].column, placed[i].row));
    for target in targets {
        let mut drawn = Vec::new();
        for &source in &blockers[target] {
            let adjacent = placed[source].depth + 1 == placed[target].depth
                && placed[source].column + 1 == placed[target].column;
            if adjacent {
                if !drawn.iter().any(|&d| placed[d] == placed[source]) {
                    drawn.push(source);
                }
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
        folds,
        folded_into,
        unlinked_from,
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
    /// one outside the unlinked group. When every worked ticket fits, the window centres the span that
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
            // A ready ticket of the unlinked group is not followed: the
            // window opens on the chains, which that group follows.
            let unlinked = self.unlinked_from.unwrap_or(usize::MAX);
            with_state(|s| matches!(s, NodeState::Ready))
                .into_iter()
                .filter(|&i| self.placed[i].column < unlinked)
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

    /// The scroll glyph at the left edge summary.
    fn scroll_left(self) -> &'static str {
        match self {
            Self::Unicode => "‹",
            Self::Ascii => "<<",
        }
    }

    fn scroll_right(self) -> &'static str {
        match self {
            Self::Unicode => "›",
            Self::Ascii => ">>",
        }
    }

    /// The first and last short id of a fold row, joined.
    fn range(self) -> &'static str {
        match self {
            Self::Unicode => "‥",
            Self::Ascii => "..",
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

    /// The legend line of a graph with an unlinked group, cut to `width` in
    /// whole items: what the columns, the lines and the marks mean, then the
    /// state glyphs. The glyph list is dropped first.
    fn legend(self, width: usize) -> String {
        let mut items = vec![
            "cols=depth".to_string(),
            "unlinked=right".to_string(),
            "line=blocks".to_string(),
            format!("{}id=blocker", self.left()),
        ];
        // The state only picks the glyph; its age is not drawn.
        for (state, name) in [
            (NodeState::Worked { age_secs: 0 }, "working"),
            (NodeState::Ready, "ready"),
            (NodeState::Held, "held"),
            (NodeState::Blocked, "blocked"),
            (NodeState::Closed, "closed"),
            (NodeState::OutOfScope, "out"),
        ] {
            items.push(format!("{}={name}", self.status(state)));
        }
        let mut kept = items.len();
        loop {
            let line = format!("legend: {}", items[..kept].join(" "));
            if line.chars().count() <= width || kept == 0 {
                return cut_hard(&line, width);
            }
            kept -= 1;
        }
    }

    /// The footer's keys. A printed frame cannot fold, so it names no `c`.
    fn scroll_keys(self, surface: Surface, folding: Folding) -> &'static str {
        match (self, surface, folding) {
            (Self::Unicode, Surface::Printed, _) => "←→ scroll  f follow  q quit",
            (Self::Unicode, Surface::Live, Folding::Off) => "←→ scroll  c fold  f follow  q quit",
            (Self::Unicode, Surface::Live, Folding::On) => "←→ scroll  c unfold  f follow  q quit",
            (Self::Ascii, Surface::Printed, _) => "<> scroll  f follow  q quit",
            (Self::Ascii, Surface::Live, Folding::Off) => "<> scroll  c fold  f follow  q quit",
            (Self::Ascii, Surface::Live, Folding::On) => "<> scroll  c unfold  f follow  q quit",
        }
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

/// A far ticket (closed or out of scope) is drawn fainter than a near one.
fn node_style(state: NodeState, reach: Reach) -> Style {
    match reach {
        Reach::Far => Style::Faint,
        Reach::Near => style_of(state),
    }
}

/// One node: glyph, short id, the ids of undrawn blockers, the name, and
/// for a worked ticket its age at the right edge. The name is cut first.
fn node_cells(
    ticket: &GraphTicket,
    state: NodeState,
    marks: &[String],
    glyphs: GlyphSet,
    style: Style,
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
    pad_node(cells(&cut_hard(&text, NODE_CONTENT), style))
}

fn pad_node(mut node: Vec<Cell>) -> Vec<Cell> {
    node.resize(
        NODE_WIDTH,
        Cell {
            ch: ' ',
            style: Style::Plain,
        },
    );
    node
}

/// A fold row: closed glyph, count, first and last short id.
fn fold_cells(fold: &Fold, glyphs: GlyphSet) -> Vec<Cell> {
    let text = format!(
        "{}{} {}{}{}",
        glyphs.status(NodeState::Closed),
        fold.members.len(),
        fold.first,
        glyphs.range(),
        fold.last
    );
    pad_node(cells(&cut_hard(&text, NODE_CONTENT), Style::Faint))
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

/// The states the edge summary and the minimap name, most urgent first.
const SUMMARY_STATES: [NodeState; 5] = [
    NodeState::Worked { age_secs: 0 },
    NodeState::Ready,
    NodeState::Held,
    NodeState::Blocked,
    NodeState::Closed,
];

/// The slot of `state` in [`SUMMARY_STATES`]; out of scope has none.
fn summary_slot(state: NodeState) -> Option<usize> {
    match state {
        NodeState::Worked { .. } => Some(0),
        NodeState::Ready => Some(1),
        NodeState::Held => Some(2),
        NodeState::Blocked => Some(3),
        NodeState::Closed => Some(4),
        NodeState::OutOfScope => None,
    }
}

/// How urgent a state is: the lower, the more urgent.
fn urgency(state: NodeState) -> usize {
    match state {
        NodeState::Worked { .. } => 0,
        NodeState::Held => 1,
        NodeState::Ready => 2,
        NodeState::Blocked => 3,
        NodeState::Closed => 4,
        NodeState::OutOfScope => 5,
    }
}

/// The tickets in `range` of columns, counted by [`SUMMARY_STATES`].
fn state_counts(
    input: &GraphInput,
    laid: &Layout,
    range: std::ops::Range<usize>,
) -> [usize; SUMMARY_STATES.len()] {
    let mut counts = [0; SUMMARY_STATES.len()];
    for (i, ticket) in input.tickets.iter().enumerate() {
        if !range.contains(&laid.placed[i].column) {
            continue;
        }
        if let Some(slot) = summary_slot(input.state_of(ticket)) {
            counts[slot] += 1;
        }
    }
    counts
}

/// What one side of the window hides: its columns and tickets by state.
struct Hidden {
    columns: usize,
    counts: [usize; SUMMARY_STATES.len()],
}

/// The side's text with only the first `kept` states counted.
fn side_text(side: &Hidden, kept: usize, edge: Edge, glyphs: GlyphSet) -> String {
    if side.columns == 0 {
        return String::new();
    }
    let counts: Vec<String> = SUMMARY_STATES
        .iter()
        .zip(side.counts)
        .take(kept)
        .filter(|(_, n)| *n > 0)
        .map(|(state, n)| format!("{}{n}", glyphs.status(*state)))
        .collect();
    let columns = format!("{} cols", side.columns);
    match edge {
        Edge::Left => {
            let mut parts = vec![glyphs.scroll_left().to_string(), columns];
            parts.extend(counts);
            parts.join(" ")
        }
        Edge::Right => {
            let mut parts = counts;
            parts.push(columns);
            parts.push(glyphs.scroll_right().to_string());
            parts.join(" ")
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Edge {
    Left,
    Right,
}

/// The line under the body: what each side hides, by state. When both sides
/// do not fit, counts drop from the least urgent state up (`✓`, `·`, `◐`,
/// `◆`, `●`); the column counts stay, and the line is cut to the width.
fn edge_summary(width: usize, left: &Hidden, right: &Hidden, glyphs: GlyphSet) -> Vec<Cell> {
    let mut line = String::new();
    for kept in (0..=SUMMARY_STATES.len()).rev() {
        let left_text = side_text(left, kept, Edge::Left, glyphs);
        let right_text = side_text(right, kept, Edge::Right, glyphs);
        let both = usize::from(!left_text.is_empty() && !right_text.is_empty());
        let used = left_text.chars().count() + right_text.chars().count() + both;
        let gap = width.saturating_sub(used - both).max(both);
        line = format!("{left_text}{}{right_text}", " ".repeat(gap));
        if used <= width {
            break;
        }
    }
    cells(&cut_hard(&line, width), Style::Dim)
}

/// One cell per visual column (or per bucket of them when they do not fit),
/// each showing the most urgent state in it, with `[` `]` around the window.
fn minimap(
    input: &GraphInput,
    laid: &Layout,
    width: usize,
    window: std::ops::Range<usize>,
    glyphs: GlyphSet,
) -> Vec<Cell> {
    let room = width.saturating_sub(2).max(1);
    let per_cell = laid.columns.div_ceil(room).max(1);
    let mut urgent: Vec<Option<NodeState>> = vec![None; laid.columns.div_ceil(per_cell)];
    for (i, ticket) in input.tickets.iter().enumerate() {
        let state = input.state_of(ticket);
        let slot = &mut urgent[laid.placed[i].column / per_cell];
        if slot.is_none_or(|seen| urgency(state) < urgency(seen)) {
            *slot = Some(state);
        }
    }
    let first = window.start / per_cell;
    let last = (window.end.max(1) - 1) / per_cell;
    let bracket = |ch| Cell {
        ch,
        style: Style::Plain,
    };
    let mut row = Vec::new();
    for (at, state) in urgent.iter().enumerate() {
        if at == first {
            row.push(bracket('['));
        }
        row.push(match state {
            Some(state) => Cell {
                ch: glyphs.status(*state),
                style: style_of(*state),
            },
            None => bracket(' '),
        });
        if at == last {
            row.push(bracket(']'));
        }
    }
    row.truncate(width);
    row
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

/// How a frame is drawn beyond its pane: where the window sits, where the
/// frame is shown, and whether far closed tickets fold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Draw {
    /// The left column of a free window; `None` follows the worked tickets.
    pub scroll: Option<usize>,
    pub surface: Surface,
    pub fold: Folding,
}

/// The frame for a pane of `width` x `height`, following the worked tickets
/// and never folding.
pub fn frame(
    input: &GraphInput,
    width: usize,
    height: usize,
    glyphs: GlyphSet,
) -> Result<Frame, LayoutError> {
    let draw = Draw {
        scroll: None,
        surface: Surface::Printed,
        fold: Folding::Off,
    };
    frame_scrolled(input, width, height, glyphs, draw).map(|(frame, _)| frame)
}

/// The frame with its window at `draw.scroll` (a free view, the header says
/// so), or following the worked tickets when it is `None`. A printed frame
/// never folds. The window it drew is returned beside it; a too-small pane
/// has none.
pub fn frame_scrolled(
    input: &GraphInput,
    width: usize,
    height: usize,
    glyphs: GlyphSet,
    draw: Draw,
) -> Result<(Frame, Option<Window>), LayoutError> {
    if width < MIN_WIDTH || height < MIN_HEIGHT {
        return Ok((too_small(width, height), None));
    }
    let folding = match draw.surface {
        Surface::Live => draw.fold,
        Surface::Printed => Folding::Off,
    };
    let reach = reach_of(input);
    let footer = height >= FOOTER_MIN_HEIGHT;
    let visible = visible_columns(width);
    // The legend row is known from the input alone, so it comes off the body
    // before the layout and the minimap check.
    let legend = height >= LEGEND_MIN_HEIGHT && has_split(input);
    let rows_without_minimap = height - 2 - usize::from(footer) - usize::from(legend);
    let (laid, with_minimap) = if height - usize::from(legend) >= MINIMAP_MIN_HEIGHT {
        let laid = layout_folded(input, rows_without_minimap - 1, folding, &reach)?;
        if laid.columns > visible {
            (laid, true)
        } else {
            (
                layout_folded(input, rows_without_minimap, folding, &reach)?,
                false,
            )
        }
    } else {
        (
            layout_folded(input, rows_without_minimap, folding, &reach)?,
            false,
        )
    };
    let body_rows = rows_without_minimap - usize::from(with_minimap);
    let focus = laid.focus(input, visible);
    let first = draw
        .scroll
        .map(|left| left.min(laid.columns.saturating_sub(visible)))
        .unwrap_or(focus.left);
    let end = (first + visible).min(laid.columns);

    let mut grid: Vec<Vec<Option<Slot>>> = vec![vec![None; body_rows]; laid.columns];
    for (i, spot) in laid.placed.iter().enumerate() {
        if laid.folded_into[i].is_none() {
            grid[spot.column][spot.row] = Some(Slot::Ticket(i));
        }
    }
    for (k, fold) in laid.folds.iter().enumerate() {
        grid[fold.placed.column][fold.placed.row] = Some(Slot::Fold(k));
    }
    let masks: Vec<Vec<[u8; GUTTER_WIDTH]>> = (first..end.saturating_sub(1))
        .map(|c| gutter_masks(&laid.lanes[c], &laid.placed, body_rows))
        .collect();

    let mut rows = vec![header(
        input,
        width,
        glyphs,
        if draw.scroll.is_some() {
            Follow::Free
        } else {
            Follow::Following
        },
        draw.surface,
    )];
    for row in 0..body_rows {
        let mut line = Vec::new();
        for column in first..end {
            match grid[column][row] {
                Some(Slot::Ticket(i)) => {
                    let ticket = &input.tickets[i];
                    let state = input.state_of(ticket);
                    line.extend(node_cells(
                        ticket,
                        state,
                        &laid.marks[i],
                        glyphs,
                        node_style(state, reach[i]),
                    ));
                }
                Some(Slot::Fold(k)) => line.extend(fold_cells(&laid.folds[k], glyphs)),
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

    rows.push(edge_summary(
        width,
        &Hidden {
            columns: first,
            counts: state_counts(input, &laid, 0..first),
        },
        &Hidden {
            columns: laid.columns - end,
            counts: state_counts(input, &laid, end..laid.columns.max(end)),
        },
        glyphs,
    ));
    if with_minimap {
        rows.push(minimap(input, &laid, width, first..end, glyphs));
    }
    if legend {
        rows.push(cells(&glyphs.legend(width), Style::Dim));
    }
    if footer {
        rows.push(cells(
            &cut_hard(glyphs.scroll_keys(draw.surface, folding), width),
            Style::Dim,
        ));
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
            Style::Dim,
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
        tickets.push(ticket("z", NodeState::Ready, &["a", "b", "c"]));
        let laid = layout(&input(tickets), 2).expect("lays out");
        // a, b sit in column 0 and c in column 1 (same depth); z is in column 2.
        assert_eq!(laid.marks[3], ["a", "b"]);
        assert!(laid.lanes[0].is_empty());
        assert_eq!(laid.lanes[1].len(), 1);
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
        let counts = out.lines().rev().nth(2).expect("counts line");
        assert!(counts.ends_with("●1 ·4 5 cols ›"), "{out}");
        assert!(!counts.contains('‹'), "{out}");
        let far = chain(8, &[(0, WORKED), (7, WORKED)]);
        let shifted = text(&far, 100, 12, GlyphSet::Ascii);
        assert!(shifted.contains("*1 .4 5 cols >>"), "{shifted}");
    }

    #[test]
    fn the_left_count_shows_columns_and_worked_tickets_it_hides() {
        // worked c5, c6 span 2 fit in 3; c1 stays worked but is hidden left.
        let g = chain(7, &[(5, WORKED), (6, WORKED)]);
        let out = text(&g, 100, 12, GlyphSet::Unicode);
        let counts = out.lines().rev().nth(2).expect("counts line");
        assert!(counts.starts_with("‹ 4 cols ·4"), "{out}");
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

    fn fold_demo() -> GraphInput {
        // c0..c4 closed chain feeding o5 (ready): c0..c2 are far, c3 and c4 near.
        let mut tickets: Vec<GraphTicket> = (0..5)
            .map(|i| {
                let blockers: Vec<String> = if i == 0 {
                    vec![]
                } else {
                    vec![format!("c{}", i - 1)]
                };
                GraphTicket {
                    id: format!("c{i}"),
                    name: format!("name of c{i}"),
                    state: NodeState::Closed,
                    blocked_by: blockers,
                }
            })
            .collect();
        tickets.push(ticket("o5", NodeState::Ready, &["c4"]));
        input(tickets)
    }

    /// Each ticket's hop distance from the nearest open ticket.
    fn distances(input: &GraphInput) -> Vec<Option<usize>> {
        distances_over(input, &blocker_indexes(input))
    }

    /// Each ticket's reach, as `true` for far.
    fn far_flags(g: &GraphInput) -> Vec<bool> {
        reach_of(g).iter().map(|r| *r == Reach::Far).collect()
    }

    /// The layout of `g` in a 9-row body.
    fn folded(g: &GraphInput, folding: Folding) -> Result<Layout, LayoutError> {
        layout_folded(g, 9, folding, &reach_of(g))
    }

    #[test]
    fn distance_runs_from_open_work_over_a_chain_and_a_diamond() {
        let g = fold_demo();
        assert_eq!(
            distances(&g),
            [Some(5), Some(4), Some(3), Some(2), Some(1), Some(0)]
        );
        let diamond = input(vec![
            ticket("a", NodeState::Closed, &[]),
            ticket("b", NodeState::Closed, &["a"]),
            ticket("c", NodeState::Closed, &["a"]),
            ticket("d", NodeState::Ready, &["b", "c"]),
        ]);
        assert_eq!(distances(&diamond), [Some(2), Some(1), Some(1), Some(0)]);
        let lone = input(vec![ticket("z", NodeState::Closed, &[])]);
        assert_eq!(distances(&lone), [None]);
    }

    #[test]
    fn only_closed_work_two_hops_out_or_unreachable_is_far() {
        let g = fold_demo();
        assert_eq!(far_flags(&g), [true, true, true, true, false, false]);
        let mut with_scope = g;
        with_scope
            .tickets
            .push(ticket("x9", NodeState::OutOfScope, &[]));
        assert!(far_flags(&with_scope)[6], "unreachable out of scope");
        let blocked = input(vec![ticket("b", NodeState::Blocked, &[])]);
        assert_eq!(far_flags(&blocked), [false]);
    }

    #[test]
    fn two_or_more_far_closed_tickets_of_a_depth_fold_and_one_does_not() {
        // s1 and s2 are isolated, so they form the unlinked group, and are
        // far: they fold there. c0 is alone in depth 0 and does not.
        let mut g = fold_demo();
        g.tickets.push(ticket("s1", NodeState::Closed, &[]));
        g.tickets.push(ticket("s2", NodeState::Closed, &[]));
        let laid = folded(&g, Folding::On).expect("lays out");
        assert_eq!(laid.folds.len(), 1);
        assert_eq!(laid.folds[0].members, [6, 7]);
        assert_eq!(
            (laid.folds[0].first.as_str(), laid.folds[0].last.as_str()),
            ("s1", "s2")
        );
        let single = folded(&fold_demo(), Folding::On).expect("lays out");
        assert!(single.folds.is_empty(), "one far closed ticket per depth");
        let off = folded(&g, Folding::Off).expect("lays out");
        assert!(off.folds.is_empty());
    }

    #[test]
    fn folding_leaves_every_depth_where_it_was() {
        let mut g = fold_demo();
        g.tickets.push(ticket("s1", NodeState::Closed, &[]));
        let off = folded(&g, Folding::Off).expect("lays out");
        let on = folded(&g, Folding::On).expect("lays out");
        let depths = |l: &Layout| l.placed.iter().map(|p| p.depth).collect::<Vec<_>>();
        assert_eq!(depths(&off), depths(&on));
        assert_eq!(off.columns, on.columns);
    }

    #[test]
    fn a_fold_row_shows_count_and_first_and_last_id_and_draws_its_edge() {
        let mut tickets: Vec<GraphTicket> = (0..4)
            .map(|i| ticket(&format!("t{i}"), NodeState::Closed, &[]))
            .collect();
        // t0..t3 are depth 0; the open o2 blocks on t3, so t3 is near.
        tickets.push(ticket("k", NodeState::Closed, &["t3"]));
        tickets.push(ticket("o", NodeState::Ready, &["k"]));
        tickets.push(ticket("o2", NodeState::Ready, &["t3"]));
        let g = input(tickets);
        let live = |glyphs| {
            frame_scrolled(
                &g,
                140,
                14,
                glyphs,
                Draw {
                    scroll: None,
                    surface: Surface::Live,
                    fold: Folding::On,
                },
            )
            .expect("lays out")
            .0
            .to_text()
        };
        let out = live(GlyphSet::Unicode);
        assert!(out.contains("✓3 t0‥t2"), "{out}");
        assert!(out.contains("✓ t3"), "near stays whole: {out}");
        assert!(!out.contains("✓ t0 "), "{out}");
        let ascii = live(GlyphSet::Ascii);
        assert!(ascii.contains("v3 t0..t2"), "{ascii}");
        assert!(ascii.is_ascii(), "{ascii}");
        let laid = folded(&g, Folding::On).expect("lays out");
        // the fold row sits above t3; only t3 has edges out of column 0
        assert_eq!(laid.folds[0].placed.row, 0);
        assert_eq!(laid.lanes[0].len(), 2);
        assert!(laid.lanes[0].iter().all(|lane| lane.sources == [3]));
    }

    #[test]
    fn a_fold_row_is_the_source_of_the_edge_into_its_target() {
        // f1, f2 far at depth 0; x (depth 1, closed, far) blocks on them; y,z open chain
        let g = input(vec![
            ticket("f1", NodeState::Closed, &[]),
            ticket("f2", NodeState::Closed, &[]),
            ticket("x", NodeState::Closed, &["f1", "f2"]),
            ticket("y", NodeState::Closed, &["x"]),
            ticket("z", NodeState::Ready, &["y"]),
        ]);
        assert_eq!(far_flags(&g), [true, true, true, false, false]);
        let laid = folded(&g, Folding::On).expect("lays out");
        assert_eq!(laid.folds.len(), 1);
        assert_eq!(laid.folds[0].members, [0, 1]);
        assert_eq!(laid.folded_into, [Some(0), Some(0), None, None, None]);
        // x is a single far closed ticket at depth 1: drawn, with one lane from the fold row.
        assert_eq!(laid.lanes[0].len(), 1);
        let lane = &laid.lanes[0][0];
        assert_eq!(lane.target, 2);
        assert_eq!(lane.sources.len(), 1, "both folded blockers share one row");
        assert_eq!(laid.placed[lane.sources[0]].row, laid.folds[0].placed.row);
    }

    fn live_text(input: &GraphInput, width: usize, height: usize, glyphs: GlyphSet) -> String {
        frame_scrolled(
            input,
            width,
            height,
            glyphs,
            Draw {
                scroll: None,
                surface: Surface::Live,
                fold: Folding::On,
            },
        )
        .expect("lays out")
        .0
        .to_text()
    }

    #[test]
    fn a_printed_frame_never_folds() {
        let mut g = fold_demo();
        g.tickets.push(ticket("s1", NodeState::Closed, &[]));
        g.tickets.push(ticket("s2", NodeState::Closed, &[]));
        let draw = Draw {
            scroll: None,
            surface: Surface::Printed,
            fold: Folding::On,
        };
        let printed = frame_scrolled(&g, 240, 14, GlyphSet::Unicode, draw)
            .expect("lays out")
            .0
            .to_text();
        assert!(
            printed.contains("✓ s1 ") && printed.contains("✓ s2 "),
            "{printed}"
        );
        assert!(!printed.contains('‥'), "{printed}");
        assert!(live_text(&g, 240, 14, GlyphSet::Unicode).contains('‥'));
    }

    #[test]
    fn far_closed_nodes_are_faint_and_near_ones_dim() {
        let g = fold_demo();
        let (frame, _) = frame_scrolled(
            &g,
            200,
            14,
            GlyphSet::Unicode,
            Draw {
                scroll: None,
                surface: Surface::Printed,
                fold: Folding::Off,
            },
        )
        .expect("lays out");
        let find = |id: &str| -> Style {
            for row in &frame.rows {
                let text: Vec<char> = row.iter().map(|c| c.ch).collect();
                let needle: Vec<char> = format!("✓ {id} ").chars().collect();
                if let Some(at) = text.windows(needle.len()).position(|w| w == needle) {
                    return row[at].style;
                }
            }
            panic!("{id} not drawn");
        };
        assert_eq!(find("c0"), Style::Faint);
        assert_eq!(find("c3"), Style::Faint);
        assert_eq!(find("c4"), Style::Dim);
    }

    /// The tickets of a wide programme: `length` tickets in a chain off one
    /// worked ticket, every third held, so the graph has many columns.
    fn wide(length: usize) -> GraphInput {
        let mut tickets = vec![ticket("w0", WORKED, &[])];
        for i in 1..=length {
            tickets.push(ticket(
                &format!("w{i}"),
                if i % 3 == 0 {
                    NodeState::Held
                } else {
                    NodeState::Closed
                },
                &[format!("w{}", i - 1).as_str()],
            ));
        }
        input(tickets)
    }

    #[test]
    fn the_edge_summary_is_never_wider_than_the_pane() {
        let left = Hidden {
            columns: 12,
            counts: [1, 3, 2, 4, 74],
        };
        let right = Hidden {
            columns: 4,
            counts: [0, 3, 1, 0, 9],
        };
        for glyphs in [GlyphSet::Unicode, GlyphSet::Ascii] {
            for width in 1..=60 {
                let line = edge_summary(width, &left, &right, glyphs);
                assert!(line.len() <= width, "{} cells at {width}", line.len());
            }
        }
    }

    #[test]
    fn the_edge_summary_counts_hidden_tickets_by_state() {
        let g = wide(20);
        let out = text(&g, 100, 12, GlyphSet::Unicode);
        let line = out.lines().rev().nth(2).expect("summary");
        assert!(line.ends_with("◐6 ✓12 18 cols ›"), "{line}");
        assert!(!line.contains('‹'), "{line}");
        let mut middle = wide(20);
        middle.tickets[0].state = NodeState::Closed;
        middle.tickets[10].state = WORKED;
        let out = text(&middle, 100, 12, GlyphSet::Unicode);
        let line = out.lines().rev().nth(2).expect("summary");
        assert!(line.starts_with("‹ ") && line.ends_with('›'), "{line}");
        let narrow = text(&middle, 40, 12, GlyphSet::Unicode);
        let line = narrow.lines().rev().nth(2).expect("summary");
        assert!(line.chars().count() <= 40, "{line}");
    }

    #[test]
    fn counts_drop_from_check_then_dot_then_held_then_ready_and_keep_columns() {
        let side = |counts| Hidden {
            columns: 12,
            counts,
        };
        let left = side([1, 3, 2, 5, 74]);
        let right = Hidden {
            columns: 4,
            counts: [0, 3, 1, 0, 9],
        };
        let line = |width| {
            edge_summary(width, &left, &right, GlyphSet::Unicode)
                .iter()
                .map(|c| c.ch)
                .collect::<String>()
                .trim_end()
                .to_string()
        };
        assert_eq!(
            line(100).split_whitespace().collect::<Vec<_>>().join(" "),
            "‹ 12 cols ●1 ◆3 ◐2 ·5 ✓74 ◆3 ◐1 ✓9 4 cols ›"
        );
        let squeezed = line(40);
        assert!(squeezed.chars().count() <= 40, "{squeezed}");
        assert!(!squeezed.contains('✓'), "{squeezed}");
        assert!(squeezed.contains("·5"), "{squeezed}");
        let tight = line(24);
        assert!(!tight.contains('◆') && !tight.contains('◐'), "{tight}");
        assert!(tight.contains("●1"), "{tight}");
        assert!(
            tight.contains("12 cols") && tight.contains("4 cols"),
            "{tight}"
        );
        assert_eq!(line(20), "‹ 12 cols   4 cols ›");
        let cut = line(10);
        assert!(cut.chars().count() <= 10, "{cut}");
    }

    #[test]
    fn the_ascii_summary_uses_double_angle_marks() {
        let g = wide(20);
        let out = text(&g, 100, 12, GlyphSet::Ascii);
        assert!(out.is_ascii(), "{out}");
        let line = out.lines().rev().nth(2).expect("summary");
        assert!(line.ends_with(">>"), "{line}");
    }

    #[test]
    fn the_minimap_marks_the_most_urgent_state_and_brackets_the_window() {
        let g = wide(20);
        let out = text(&g, 100, 12, GlyphSet::Unicode);
        let map = out.lines().rev().nth(1).expect("minimap");
        assert!(map.contains('[') && map.contains(']'), "{map}");
        assert!(map.starts_with("[●"), "worked first: {map}");
        let plain: String = map.chars().filter(|c| !"[]".contains(*c)).collect();
        assert_eq!(plain.chars().count(), 21, "{map}");
        let ascii = text(&g, 100, 12, GlyphSet::Ascii);
        let map = ascii.lines().rev().nth(1).expect("minimap");
        assert!(map.starts_with("[*"), "{map}");
        assert!(map.contains('~') && map.contains('v'), "{map}");
        // priority: a held and a closed ticket in one column show the held one
        let mixed = input(vec![
            ticket("a", NodeState::Closed, &[]),
            ticket("b", NodeState::Held, &[]),
            ticket("c", NodeState::OutOfScope, &["a"]),
            ticket("d", NodeState::Blocked, &["c"]),
            ticket("e", NodeState::Ready, &["d"]),
            ticket("f", NodeState::Closed, &["e", "b"]),
        ]);
        let shown = text(&mixed, 40, 12, GlyphSet::Ascii);
        let map = shown.lines().rev().nth(1).expect("minimap");
        assert!(map.contains('~'), "held beats closed in column 0: {map}");
    }

    #[test]
    fn minimap_cells_cover_several_columns_when_they_do_not_fit() {
        let g = wide(120);
        let out = text(&g, 40, 12, GlyphSet::Unicode);
        let map = out.lines().rev().nth(1).expect("minimap");
        assert!(map.chars().count() <= 40, "{map}");
        let open = map.find('[').expect("open");
        let close = map.find(']').expect("close");
        assert!(open < close, "{map}");
        assert!(map.starts_with("[●"), "{map}");
        // 121 columns over 38 cells: three columns per cell
        let plain: String = map.chars().filter(|c| !"[]".contains(*c)).collect();
        assert_eq!(
            plain.chars().count(),
            121usize.div_ceil(121usize.div_ceil(38))
        );
    }

    #[test]
    fn the_minimap_goes_first_then_the_footer_in_a_short_pane() {
        let g = wide(20);
        let rows = |height| text(&g, 100, height, GlyphSet::Unicode).lines().count();
        let minimap = |height| {
            text(&g, 100, height, GlyphSet::Unicode)
                .lines()
                .any(|l| l.contains('['))
        };
        assert!(minimap(10));
        assert!(!minimap(9));
        assert!(text(&g, 100, 9, GlyphSet::Unicode).contains("q quit"));
        assert!(text(&g, 100, 8, GlyphSet::Unicode).contains("q quit"));
        assert!(!text(&g, 100, 7, GlyphSet::Unicode).contains("q quit"));
        assert_eq!(rows(9), 9);
        assert_eq!(rows(10), 10);
    }

    #[test]
    fn the_footer_reads_unfold_while_folded() {
        let g = fold_demo();
        assert!(live_text(&g, 100, 12, GlyphSet::Unicode).contains("c unfold"));
        let printed = text(&g, 100, 12, GlyphSet::Unicode);
        assert!(printed.contains("←→ scroll  f follow"), "{printed}");
        assert!(!printed.contains("c fold"), "a printed frame cannot fold");
    }

    #[test]
    fn no_line_is_wider_than_the_pane_folded_or_not_in_either_glyph_set() {
        let mut g = wide(30);
        g.tickets.push(ticket("s1", NodeState::Closed, &[]));
        g.tickets.push(ticket("s2", NodeState::Closed, &[]));
        for fold in [Folding::Off, Folding::On] {
            for width in 40..130 {
                for height in [6, 7, 8, 9, 10, 12, 24] {
                    for glyphs in [GlyphSet::Unicode, GlyphSet::Ascii] {
                        let (frame, _) = frame_scrolled(
                            &g,
                            width,
                            height,
                            glyphs,
                            Draw {
                                scroll: None,
                                surface: Surface::Live,
                                fold,
                            },
                        )
                        .expect("lays out");
                        let out = frame.to_text();
                        for line in out.lines() {
                            assert!(
                                line.chars().count() <= width,
                                "{width}x{height} fold={fold:?}: {line}"
                            );
                        }
                        assert!(out.lines().count() <= height, "{width}x{height}");
                        if glyphs == GlyphSet::Ascii {
                            assert!(out.is_ascii(), "{width}x{height}: {out}");
                        }
                    }
                }
            }
        }
    }

    fn trimmed(out: &str) -> String {
        out.lines()
            .map(str::trim_end)
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn isolated_only() -> GraphInput {
        input(vec![
            ticket("i1", NodeState::Ready, &[]),
            ticket("i2", NodeState::Blocked, &[]),
            ticket("i3", NodeState::Closed, &[]),
        ])
    }

    /// Frames captured before the unlinked group existed: a map with only
    /// connected tickets, or only isolated ones, still prints as it did.
    #[test]
    fn a_map_with_no_split_prints_as_it_always_did() {
        let blank = "";
        let mut connected = vec![
            "demo *0 working +0 ready v0 closed ? keys",
            ". c0 name of c0         ------ . c1 name of c1",
        ];
        connected.extend([blank; 7]);
        let hidden = format!("{}.1 1 cols >>", " ".repeat(68));
        connected.extend([hidden.as_str(), "[..].", "<> scroll  f follow  q quit"]);
        assert_eq!(
            trimmed(&text(&chain(3, &[]), 80, 12, GlyphSet::Ascii)),
            connected.join("\n")
        );
        let mut isolated = vec![
            "demo ●0 working ◆1 ready ✓1 closed ? keys",
            "◆ i1 name of i1",
            "· i2 name of i2",
            "✓ i3 name of i3",
        ];
        isolated.extend([blank; 7]);
        isolated.push("←→ scroll  f follow  q quit");
        assert_eq!(
            trimmed(&text(&isolated_only(), 80, 12, GlyphSet::Unicode)),
            isolated.join("\n")
        );
    }

    /// A chain of three plus `n` isolated tickets.
    fn split_map(isolated: usize) -> GraphInput {
        let mut tickets = vec![
            ticket("a1", NodeState::Closed, &[]),
            ticket("a2", NodeState::Ready, &["a1"]),
            ticket("a3", NodeState::Blocked, &["a2"]),
        ];
        for n in 0..isolated {
            tickets.push(ticket(&format!("i{n}"), NodeState::Blocked, &[]));
        }
        input(tickets)
    }

    #[test]
    fn isolated_tickets_take_trailing_columns_after_a_blank_gutter() {
        let g = split_map(4);
        let laid = layout(&g, 9).expect("lays out");
        let columns: Vec<usize> = laid.placed.iter().map(|p| p.column).collect();
        assert_eq!(columns, [0, 1, 2, 3, 3, 3, 3]);
        assert_eq!(laid.unlinked_from, Some(3));
        assert!(laid.lanes[2].is_empty(), "no lane into the unlinked group");
        let rows: Vec<usize> = laid.placed.iter().map(|p| p.row).collect();
        assert_eq!(&rows[3..], [0, 1, 2, 3]);
    }

    #[test]
    fn all_connected_or_all_isolated_has_no_unlinked_group() {
        assert_eq!(layout(&chain(3, &[]), 9).unwrap().unlinked_from, None);
        assert_eq!(layout(&isolated_only(), 9).unwrap().unlinked_from, None);
    }

    #[test]
    fn a_ticket_with_only_an_outside_blocker_is_isolated_and_keeps_its_mark() {
        let mut g = split_map(0);
        g.tickets
            .push(ticket("o1", NodeState::Ready, &["elsewhere"]));
        let laid = layout(&g, 9).expect("lays out");
        assert_eq!(laid.unlinked_from, Some(3));
        assert_eq!(laid.placed[3].column, 3);
    }

    #[test]
    fn chains_sharing_depths_keep_their_rows_together() {
        // Components: {a1, b2} and {b1, a2}. By id alone depth 1 reads
        // a2, b2; by component the chain of a1 comes first: b2, a2.
        let g = input(vec![
            ticket("a1", NodeState::Closed, &[]),
            ticket("b1", NodeState::Closed, &[]),
            ticket("a2", NodeState::Ready, &["b1"]),
            ticket("b2", NodeState::Ready, &["a1"]),
        ]);
        let laid = layout(&g, 9).expect("lays out");
        let row = |at: usize| laid.placed[at].row;
        assert_eq!((row(0), row(1)), (0, 1));
        assert_eq!((row(3), row(2)), (0, 1));
    }

    #[test]
    fn a_ready_isolated_ticket_does_not_pull_the_window_off_the_chain() {
        let mut g = split_map(3);
        g.tickets[3].state = NodeState::Ready;
        g.tickets[1].state = NodeState::Blocked;
        let laid = layout(&g, 9).expect("lays out");
        assert_eq!(
            laid.focus(&g, 2),
            Focus {
                anchor: None,
                left: 0
            }
        );
        g.tickets[1].state = NodeState::Ready;
        let laid = layout(&g, 9).expect("lays out");
        assert_eq!(laid.focus(&g, 2).anchor, Some(1));
    }

    #[test]
    fn the_gutter_before_the_unlinked_group_draws_no_edge() {
        let g = split_map(2);
        let out = text(&g, 120, 12, GlyphSet::Ascii);
        let row = out.lines().nth(1).expect("first body row");
        let gutter: String = row.chars().skip(3 * 31 - 7).take(7).collect();
        assert_eq!(gutter.trim(), "", "{row}");
        assert!(row.contains("i0"), "{row}");
    }

    #[test]
    fn the_legend_row_comes_off_the_body_at_nine_rows() {
        let g = split_map(4);
        let count = |height: usize| text(&g, 100, height, GlyphSet::Ascii).lines().count();
        assert!(!text(&g, 100, 8, GlyphSet::Ascii).contains("legend:"));
        for height in [9, 10, 11] {
            let out = text(&g, 100, height, GlyphSet::Ascii);
            assert!(out.contains("legend:"), "{height}");
            assert_eq!(count(height), height, "{height}");
        }
        // Minimap: only with more than a window of columns.
        let wide = {
            let mut g = split_map(0);
            g.tickets
                .extend((0..40).map(|n| ticket(&format!("i{n}"), NodeState::Blocked, &[])));
            g
        };
        let minimap = |height: usize| {
            text(&wide, 100, height, GlyphSet::Ascii)
                .lines()
                .any(|l| l.starts_with('['))
        };
        assert!(!minimap(10), "a split frame loses the minimap at 10");
        assert!(minimap(11));
        let unsplit = text(&chain(8, &[]), 100, 10, GlyphSet::Ascii);
        assert!(unsplit.lines().any(|l| l.starts_with('[')), "{unsplit}");
    }

    #[test]
    fn the_legend_is_ascii_in_ascii_and_cut_in_whole_items() {
        let ascii = GlyphSet::Ascii.legend(200);
        assert!(ascii.is_ascii(), "{ascii}");
        let unicode = GlyphSet::Unicode.legend(200);
        for glyph in ['●', '◆', '◐', '·', '✓', '×', '◂'] {
            assert!(unicode.contains(glyph), "{glyph}");
        }
        for state in ["working", "ready", "held", "blocked", "closed", "out"] {
            assert!(ascii.contains(state) && unicode.contains(state), "{state}");
        }
        for width in [30, 40, 80] {
            for glyphs in [GlyphSet::Ascii, GlyphSet::Unicode] {
                let line = glyphs.legend(width);
                assert!(line.chars().count() <= width, "{width}: {line}");
            }
        }
        let forty = GlyphSet::Ascii.legend(40);
        assert_eq!(forty, "legend: cols=depth unlinked=right");
        let thirty = GlyphSet::Ascii.legend(30);
        assert_eq!(thirty, "legend: cols=depth");
    }

    #[test]
    fn a_split_frame_fits_every_width_and_ascii_stays_ascii() {
        let g = split_map(30);
        for width in 40..130 {
            for height in [6, 8, 9, 10, 11, 24] {
                for glyphs in [GlyphSet::Unicode, GlyphSet::Ascii] {
                    let out = text(&g, width, height, glyphs);
                    for line in out.lines() {
                        assert!(line.chars().count() <= width, "{width}x{height}: {line}");
                    }
                    assert!(out.lines().count() <= height, "{width}x{height}");
                    if glyphs == GlyphSet::Ascii {
                        assert!(out.is_ascii(), "{width}x{height}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_unlinked_group_wraps_and_a_far_closed_one_folds_inside_it() {
        let mut g = split_map(0);
        g.tickets
            .extend((0..12).map(|n| ticket(&format!("i{n:02}"), NodeState::Blocked, &[])));
        g.tickets.push(ticket("z1", NodeState::Closed, &[]));
        g.tickets.push(ticket("z2", NodeState::Closed, &[]));
        let laid = layout(&g, 5).expect("lays out");
        let from = laid.unlinked_from.expect("split");
        assert!(laid.columns - from >= 3, "wraps into sub-columns");
        let live = layout_folded(&g, 5, Folding::On, &reach_of(&g)).expect("lays out");
        assert_eq!(live.folds.len(), 1);
        assert!(live.folds[0].placed.column >= from);
        assert_eq!(live.folds[0].members.len(), 2);
    }

    #[test]
    fn a_scrolled_frame_counts_the_hidden_unlinked_group() {
        let g = split_map(6);
        let draw = Draw {
            scroll: Some(0),
            surface: Surface::Printed,
            fold: Folding::Off,
        };
        let (frame, window) = frame_scrolled(&g, 40, 12, GlyphSet::Ascii, draw).expect("frame");
        let window = window.expect("window");
        assert!(window.columns > window.visible);
        let out = frame.to_text();
        // 3 chain columns, one per window of 1; i0..i5 sit in the hidden group.
        assert!(out.contains("cols >>"), "{out}");
        assert!(out.lines().any(|l| l.starts_with('[')), "minimap: {out}");
        let summary = out
            .lines()
            .find(|l| l.contains("cols >>"))
            .expect("summary");
        assert!(summary.contains(".7"), "a3 and the six unlinked: {summary}");
    }
}
