use super::super::frontier::format_age;
use super::super::render::{blank, cells, cut};
use super::super::render::{Cell, Frame, GlyphSet, Style};
use super::{
    has_split, layout_folded, reach_of, short_id, Fold, Folding, GraphInput, GraphTicket, Lane,
    Layout, LayoutError, NodeState, Placed, Reach, Slot, FOOTER_MIN_HEIGHT, GUTTER_WIDTH,
    KEYS_HINT, LEGEND_MIN_HEIGHT, MARKS_SHOWN, MINIMAP_MIN_HEIGHT, MIN_HEIGHT, MIN_WIDTH,
    NODE_CONTENT, NODE_WIDTH,
};

pub(super) const UP: u8 = 1;
pub(super) const DOWN: u8 = 2;
pub(super) const LEFT: u8 = 4;
pub(super) const RIGHT: u8 = 8;

impl GlyphSet {
    pub(super) fn status(self, state: NodeState) -> char {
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
    pub(super) fn left(self) -> char {
        match self {
            Self::Unicode => '◂',
            Self::Ascii => '<',
        }
    }

    /// The scroll glyph at the left edge summary.
    pub(super) fn scroll_left(self) -> &'static str {
        match self {
            Self::Unicode => "‹",
            Self::Ascii => "<<",
        }
    }

    pub(super) fn scroll_right(self) -> &'static str {
        match self {
            Self::Unicode => "›",
            Self::Ascii => ">>",
        }
    }

    /// The first and last short id of a fold row, joined.
    pub(super) fn range(self) -> &'static str {
        match self {
            Self::Unicode => "‥",
            Self::Ascii => "..",
        }
    }

    pub(super) fn edge(self, mask: u8) -> char {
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
    pub(super) fn legend(self, width: usize) -> String {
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
    pub(super) fn scroll_keys(self, surface: Surface, folding: Folding) -> &'static str {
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

pub(super) fn style_of(state: NodeState) -> Style {
    match state {
        NodeState::Worked { .. } => Style::Bold,
        NodeState::Ready => Style::Cyan,
        NodeState::Held => Style::Yellow,
        NodeState::Blocked => Style::Plain,
        NodeState::Closed | NodeState::OutOfScope => Style::Dim,
    }
}

/// A far ticket (closed or out of scope) is drawn fainter than a near one.
pub(super) fn node_style(state: NodeState, reach: Reach) -> Style {
    match reach {
        Reach::Far => Style::Faint,
        Reach::Near => style_of(state),
    }
}

/// One node: glyph, short id, the ids of undrawn blockers, the name, and
/// for a worked ticket its age at the right edge. The name is cut first.
pub(super) fn node_cells(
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

pub(super) fn pad_node(mut node: Vec<Cell>) -> Vec<Cell> {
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
pub(super) fn fold_cells(fold: &Fold, glyphs: GlyphSet) -> Vec<Cell> {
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

pub(super) fn cut_hard(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// The edge bits of a horizontal run from `from` to `to`, to merge into a row.
pub(super) fn hline(from: usize, to: usize) -> [u8; GUTTER_WIDTH] {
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
pub(super) fn merged(row: [u8; GUTTER_WIDTH], run: [u8; GUTTER_WIDTH]) -> [u8; GUTTER_WIDTH] {
    std::array::from_fn(|at| row[at] | run[at])
}

/// The edge bits of one gutter, a row per body line.
pub(super) fn gutter_masks(
    lanes: &[Lane],
    placed: &[Placed],
    rows: usize,
) -> Vec<[u8; GUTTER_WIDTH]> {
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

pub(super) fn visible_columns(width: usize) -> usize {
    ((width + GUTTER_WIDTH) / (NODE_WIDTH + GUTTER_WIDTH)).max(1)
}

pub(super) fn too_small(width: usize, height: usize) -> Frame {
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
pub(super) enum Follow {
    Following,
    Free,
}

pub(super) fn header(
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
pub(super) const SUMMARY_STATES: [NodeState; 5] = [
    NodeState::Worked { age_secs: 0 },
    NodeState::Ready,
    NodeState::Held,
    NodeState::Blocked,
    NodeState::Closed,
];

/// The slot of `state` in [`SUMMARY_STATES`]; out of scope has none.
pub(super) fn summary_slot(state: NodeState) -> Option<usize> {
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
pub(super) fn urgency(state: NodeState) -> usize {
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
pub(super) fn state_counts(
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
pub(super) struct Hidden {
    pub(super) columns: usize,
    pub(super) counts: [usize; SUMMARY_STATES.len()],
}

/// The side's text with only the first `kept` states counted.
pub(super) fn side_text(side: &Hidden, kept: usize, edge: Edge, glyphs: GlyphSet) -> String {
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
pub(super) enum Edge {
    Left,
    Right,
}

/// The line under the body: what each side hides, by state. When both sides
/// do not fit, counts drop from the least urgent state up (`✓`, `·`, `◐`,
/// `◆`, `●`); the column counts stay, and the line is cut to the width.
pub(super) fn edge_summary(
    width: usize,
    left: &Hidden,
    right: &Hidden,
    glyphs: GlyphSet,
) -> Vec<Cell> {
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
pub(super) fn minimap(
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

// holds-until: 2027-03-31 — moved unchanged by t35; splitting the function is its own change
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
