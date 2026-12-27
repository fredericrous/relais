use std::collections::BTreeSet;

use super::{
    has_split, layout_folded, reach_of, short_id, Folding, GraphInput, GraphTicket, Lane, Layout,
    LayoutError, NodeState, Placed, Reach, FOOTER_MIN_HEIGHT, GUTTER_WIDTH, KEYS_HINT,
    LEGEND_MIN_HEIGHT, MARKS_SHOWN, MAX_NODE_WIDTH, MIN_HEIGHT, MIN_LIVE_COLUMNS, MIN_WIDTH,
    NODE_WIDTH, PANEL_MIN_HEIGHT, PANEL_ROWS, PREFERRED_NODE_WIDTH,
};
use greenlift_view::cells::{blank, cells, cut, Cell, Frame, GlyphSet, Style, Tint};
use greenlift_view::format_age;

pub(super) const UP: u8 = 1;
pub(super) const DOWN: u8 = 2;
pub(super) const LEFT: u8 = 4;
pub(super) const RIGHT: u8 = 8;

/// The glyphs only the map draws with.
pub(crate) trait MapGlyphs {
    fn status(self, state: NodeState) -> char;

    /// Also the mark of an edge that is not drawn.
    fn left(self) -> char;

    /// The scroll glyph at the left edge summary.
    fn scroll_left(self) -> &'static str;

    fn scroll_right(self) -> &'static str;

    fn edge(self, mask: u8) -> char;

    /// The legend line of a graph with an unlinked group, cut to `width` in
    /// whole items: what the columns, the lines and the marks mean, then the
    /// state glyphs. The glyph list is dropped first.
    fn legend(self, width: usize) -> String;

    /// The footer's keys, cut in whole hints: `Home End`, then `f follow`,
    /// then the `c` hint, then the moves go first; `? keys  q quit` stay.
    /// A printed frame names no cursor and no `c`.
    fn footer(self, surface: Surface, folding: Folding, width: usize) -> String;

    /// A rule's line glyph.
    fn rule(self) -> char;

    /// What separates the parts of one line: ` · `.
    fn dot(self) -> &'static str;

    /// What stands for an empty list.
    fn none(self) -> &'static str;
}

impl MapGlyphs for GlyphSet {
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

    fn left(self) -> char {
        match self {
            Self::Unicode => '◂',
            Self::Ascii => '<',
        }
    }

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

    fn footer(self, surface: Surface, folding: Folding, width: usize) -> String {
        let items: Vec<&str> = match (self, surface) {
            (Self::Unicode, Surface::Printed) => vec!["←→ scroll", "f follow", "q quit"],
            (Self::Ascii, Surface::Printed) => vec!["<> scroll", "f follow", "q quit"],
            (glyphs, Surface::Live) => vec![
                match glyphs {
                    Self::Unicode => "↑↓←→ move",
                    Self::Ascii => "arrows/hjkl move",
                },
                "Home End",
                match folding {
                    Folding::On => "c show closed",
                    Folding::Off => "c hide closed",
                },
                "f follow",
                "? keys",
                "q quit",
            ],
        };
        // The order hints leave in, by index; the last ones are never dropped.
        let drop_order: &[usize] = match surface {
            Surface::Printed => &[0, 1],
            Surface::Live => &[1, 3, 2, 0],
        };
        let mut kept = vec![true; items.len()];
        let mut dropped = drop_order.iter();
        loop {
            let line = items
                .iter()
                .zip(&kept)
                .filter(|(_, k)| **k)
                .map(|(item, _)| *item)
                .collect::<Vec<_>>()
                .join("  ");
            if line.chars().count() <= width {
                return line;
            }
            match dropped.next() {
                Some(&at) => kept[at] = false,
                None => return cut_hard(&line, width),
            }
        }
    }

    fn rule(self) -> char {
        match self {
            Self::Unicode => '─',
            Self::Ascii => '-',
        }
    }

    fn dot(self) -> &'static str {
        match self {
            Self::Unicode => " · ",
            Self::Ascii => " - ",
        }
    }

    fn none(self) -> &'static str {
        match self {
            Self::Unicode => "—",
            Self::Ascii => "-",
        }
    }
}

pub(super) fn style_of(state: NodeState) -> Style {
    match state {
        NodeState::Worked { .. } => Style::Green,
        NodeState::Ready => Style::Cyan,
        NodeState::Held => Style::Yellow,
        NodeState::Blocked => Style::Plain,
        NodeState::Closed | NodeState::OutOfScope => Style::Dim,
    }
}

/// The colour a selected node keeps.
pub(super) fn tint_of(state: NodeState) -> Tint {
    match state {
        NodeState::Worked { .. } => Tint::Green,
        NodeState::Ready => Tint::Cyan,
        NodeState::Held => Tint::Yellow,
        NodeState::Blocked | NodeState::Closed | NodeState::OutOfScope => Tint::Plain,
    }
}

/// A far ticket (closed or out of scope) is drawn fainter than a near one.
pub(super) fn node_style(state: NodeState, reach: Reach) -> Style {
    match reach {
        Reach::Far => Style::Faint,
        Reach::Near => style_of(state),
    }
}

/// The selected ticket: reverse video over its state's colour.
pub(super) fn selected_style(state: NodeState) -> Style {
    Style::Selected(tint_of(state))
}

/// One node `width` cells wide: glyph, short id, the ids of undrawn
/// blockers, the name, and for a worked ticket its age at the right edge.
/// The name is cut first; the last cell is always blank.
pub(super) fn node_cells(
    ticket: &GraphTicket,
    state: NodeState,
    marks: &[String],
    glyphs: GlyphSet,
    style: Style,
    width: usize,
) -> Vec<Cell> {
    let content = width.saturating_sub(1);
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
    let room = content
        .saturating_sub(head.chars().count())
        .saturating_sub(reserved);
    let mut text = format!("{head}{}", cut(&ticket.name, room, glyphs));
    if let Some(age) = age {
        let used = text.chars().count();
        let gap = content.saturating_sub(used + age.chars().count());
        text.push_str(&" ".repeat(gap.max(1)));
        text.push_str(&age);
    }
    let mut node = cells(&cut_hard(&text, content), style);
    node.resize(
        width,
        Cell {
            ch: ' ',
            style: Style::Plain,
        },
    );
    node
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
    placed: &[Option<Placed>],
    rows: usize,
) -> Vec<[u8; GUTTER_WIDTH]> {
    let mut grid = vec![[0u8; GUTTER_WIDTH]; rows];
    // A lane only ever joins drawn tickets; a row is read as 0 otherwise.
    let row_of = |i: usize| placed[i].map_or(0, |spot| spot.row);
    for (lane_at, lane) in lanes.iter().enumerate() {
        let x = 1 + lane_at;
        let target_row = row_of(lane.target);
        let mut low = target_row;
        let mut high = target_row;
        for &source in &lane.sources {
            let row = row_of(source);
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

/// How many columns a pane `width` wide shows when each is `node` cells.
pub(super) fn fit(width: usize, node: usize) -> usize {
    ((width + GUTTER_WIDTH) / (node + GUTTER_WIDTH)).max(1)
}

/// The columns a pane shows of a layout `columns` wide, and the width of
/// each node. A printed frame cannot scroll, so it keeps as many columns as
/// fit at [`NODE_WIDTH`]; the live view takes those that fit at
/// [`PREFERRED_NODE_WIDTH`], but no fewer than [`MIN_LIVE_COLUMNS`] of the
/// narrow ones. Either way the pane is then shared out, up to
/// [`MAX_NODE_WIDTH`] a node.
pub(super) fn columns_and_width(width: usize, columns: usize, surface: Surface) -> (usize, usize) {
    let narrow = fit(width, NODE_WIDTH);
    let wanted = match surface {
        Surface::Printed => narrow,
        Surface::Live => fit(width, PREFERRED_NODE_WIDTH).max(narrow.min(MIN_LIVE_COLUMNS)),
    };
    let visible = wanted.min(columns.max(1));
    let node = ((width + GUTTER_WIDTH) / visible)
        .saturating_sub(GUTTER_WIDTH)
        .clamp(NODE_WIDTH, MAX_NODE_WIDTH);
    (visible, node)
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

/// The header: the slug, then each state's count in its colour, then the
/// keys hint. `hidden` is how many closed tickets the live view leaves out.
pub(super) fn header(
    input: &GraphInput,
    width: usize,
    glyphs: GlyphSet,
    follow: Follow,
    surface: Surface,
    hidden: usize,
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
    // The state after the name is its own part: a short row cuts the name
    // and keeps `paused` and `idle`.
    let mut state = String::new();
    if input.paused {
        state.push_str(" paused");
    }
    if working == 0 && surface == Surface::Live {
        state.push_str(" idle");
    }
    let mut parts: Vec<(String, Style)> = vec![
        (input.slug.clone(), Style::Bold),
        (state, Style::Bold),
        (
            format!(
                " {}{working} working",
                glyphs.status(NodeState::Worked { age_secs: 0 })
            ),
            Style::Green,
        ),
        (
            format!(" {}{ready} ready", glyphs.status(NodeState::Ready)),
            Style::Cyan,
        ),
    ];
    if held > 0 {
        parts.push((
            format!(" {}{held} held", glyphs.status(NodeState::Held)),
            Style::Yellow,
        ));
    }
    parts.push((
        format!(" {}{closed} closed", glyphs.status(NodeState::Closed)),
        Style::Dim,
    ));
    let room = width.saturating_sub(KEYS_HINT.len());
    let used = |parts: &[(String, Style)]| -> usize {
        parts.iter().map(|(text, _)| text.chars().count()).sum()
    };
    let mut free_hint = match (follow, glyphs) {
        (Follow::Following, _) => "",
        (Follow::Free, GlyphSet::Unicode) => " free · f to follow",
        (Follow::Free, GlyphSet::Ascii) => " free - f to follow",
    };
    // A short row gives up, in order: the hidden count (the footer's `c`
    // says it), the programme name down to one cell, the long free hint,
    // then the counts from the last; the name, its state, the working
    // count and the hint stay.
    if hidden > 0 {
        let hidden_text = format!(" ({hidden} hidden)");
        if used(&parts) + hidden_text.chars().count() + free_hint.chars().count() <= room {
            parts.push((hidden_text, Style::Dim));
        }
    }
    let over = |parts: &[(String, Style)], hint: &str| {
        (used(parts) + hint.chars().count()).saturating_sub(room)
    };
    let excess = over(&parts, free_hint);
    if excess > 0 {
        let name_cells = parts[0].0.chars().count();
        let keep = name_cells.saturating_sub(excess).max(1);
        parts[0].0 = cut(&parts[0].0, keep, glyphs);
    }
    if follow == Follow::Free && over(&parts, free_hint) > 0 {
        free_hint = " f follow";
    }
    // The name, its state and the working count are the first three parts.
    while parts.len() > 3 && over(&parts, free_hint) > 0 {
        parts.pop();
    }
    if !free_hint.is_empty() {
        parts.push((free_hint.to_string(), Style::Bold));
    }
    let styles: Vec<Style> = parts
        .iter()
        .flat_map(|(text, style)| std::iter::repeat_n(*style, text.chars().count()))
        .collect();
    let text: String = parts.iter().map(|(text, _)| text.as_str()).collect();
    let mut row: Vec<Cell> = cut(&text, room, glyphs)
        .chars()
        .zip(styles)
        .map(|(ch, style)| Cell { ch, style })
        .collect();
    row.extend(cells(KEYS_HINT, Style::Dim));
    row
}

/// The states the edge summary names, most urgent first.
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

/// The drawn tickets in `range` of columns, counted by [`SUMMARY_STATES`].
pub(super) fn state_counts(
    input: &GraphInput,
    laid: &Layout,
    range: std::ops::Range<usize>,
) -> [usize; SUMMARY_STATES.len()] {
    let mut counts = [0; SUMMARY_STATES.len()];
    for (i, spot) in laid.drawn() {
        if !range.contains(&spot.column) {
            continue;
        }
        if let Some(slot) = summary_slot(input.state_of(&input.tickets[i])) {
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

/// What a state is called in the detail panel.
fn state_words(state: NodeState) -> String {
    match state {
        NodeState::Worked { age_secs } => format!("working {}", format_age(age_secs)),
        NodeState::Ready => "ready".to_string(),
        NodeState::Held => "held".to_string(),
        NodeState::Blocked => "blocked".to_string(),
        NodeState::Closed => "closed".to_string(),
        NodeState::OutOfScope => "out of scope".to_string(),
    }
}

/// `text` in lines of at most `width` characters, broken between words; a
/// word longer than a line is broken inside.
pub(super) fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    let mut used = 0;
    for word in text.split_whitespace() {
        let mut chars: Vec<char> = word.chars().collect();
        while !chars.is_empty() {
            let need = chars.len() + usize::from(used > 0);
            if used + need <= width {
                if used > 0 {
                    line.push(' ');
                }
                line.extend(chars.drain(..));
                used += need;
            } else if used > 0 {
                lines.push(std::mem::take(&mut line));
                used = 0;
            } else {
                let rest = chars.split_off(width);
                lines.push(chars.iter().collect());
                chars = rest;
            }
        }
    }
    if used > 0 {
        lines.push(line);
    }
    lines
}

/// The links line of the panel: the ticket's in-programme blockers (a
/// closed one marked with the closed glyph) and the tickets it blocks, each
/// list cut to the same count with `+N` so the line fits `width`.
fn links_line(input: &GraphInput, at: usize, width: usize, glyphs: GlyphSet) -> String {
    let index = |id: &str| input.tickets.iter().position(|t| t.id == id);
    let ticket = &input.tickets[at];
    let blockers: Vec<String> = ticket
        .blocked_by
        .iter()
        .filter_map(|id| index(id))
        .map(|i| {
            let other = &input.tickets[i];
            let id = short_id(&other.id);
            match input.state_of(other) {
                NodeState::Closed => format!("{}{id}", glyphs.status(NodeState::Closed)),
                NodeState::Worked { .. }
                | NodeState::Ready
                | NodeState::Held
                | NodeState::Blocked
                | NodeState::OutOfScope => id.to_string(),
            }
        })
        .collect();
    let blocks: Vec<String> = input
        .tickets
        .iter()
        .filter(|other| other.blocked_by.contains(&ticket.id))
        .map(|other| short_id(&other.id).to_string())
        .collect();
    let list = |ids: &[String], shown: usize| {
        if ids.is_empty() {
            return glyphs.none().to_string();
        }
        let mut text = ids[..shown.min(ids.len())].join(" ");
        if ids.len() > shown {
            if shown > 0 {
                text.push(' ');
            }
            text.push_str(&format!("+{}", ids.len() - shown));
        }
        text
    };
    let longest = blockers.len().max(blocks.len());
    let mut line = String::new();
    for shown in (0..=longest).rev() {
        line = format!(
            "  blocked by: {}   blocks: {}",
            list(&blockers, shown),
            list(&blocks, shown)
        );
        if line.chars().count() <= width {
            break;
        }
    }
    cut_hard(&line, width)
}

/// The detail panel for the selected ticket: always [`PANEL_ROWS`] rows.
pub(super) fn panel(
    input: &GraphInput,
    at: Option<usize>,
    width: usize,
    glyphs: GlyphSet,
) -> Vec<Vec<Cell>> {
    let rule = glyphs.rule();
    let Some(at) = at else {
        let mut rows = vec![cells(&rule.to_string().repeat(width), Style::Dim)];
        rows.resize(PANEL_ROWS, Vec::new());
        return rows;
    };
    let ticket = &input.tickets[at];
    let state = input.state_of(ticket);
    let title = format!("{rule} {} ", short_id(&ticket.id));
    let fill = width.saturating_sub(title.chars().count());
    let mut rows = vec![cells(
        &cut_hard(&format!("{title}{}", rule.to_string().repeat(fill)), width),
        Style::Dim,
    )];
    rows.push(cells(
        &cut(
            &format!(
                "{} {}{}{}",
                glyphs.status(state),
                state_words(state),
                glyphs.dot(),
                ticket.id
            ),
            width,
            glyphs,
        ),
        style_of(state),
    ));
    let name_width = width.saturating_sub(2);
    let mut name = wrap(&ticket.name, name_width);
    if name.len() > 2 {
        // A name past two lines keeps the start of its second and says so.
        let rest = name[1..].join(" ");
        name.truncate(1);
        name.push(cut(&rest, name_width, glyphs));
    }
    name.resize(2, String::new());
    for line in name {
        rows.push(cells(&format!("  {line}"), Style::Plain));
    }
    rows.push(cells(&links_line(input, at, width, glyphs), Style::Plain));
    rows
}

/// A drawn node's place, for the cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavNode {
    pub id: String,
    pub column: usize,
    pub row: usize,
}

/// Where the cursor goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    Up,
    Down,
    Left,
    Right,
    First,
    Last,
}

/// Every drawn node's place in the layout (the whole layout, not only the
/// window), the ticket a frame drew selected and the one it follows. The
/// cursor moves over this map, so several keys read before the next frame
/// each take a step.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Nav {
    pub nodes: Vec<NavNode>,
    pub selected: Option<String>,
    /// Where a following cursor sits: the followed ticket, else the first
    /// open drawn one.
    pub anchor: Option<String>,
}

impl Nav {
    /// The ticket one `to` move from `from` (the drawn selection when
    /// `from` is not drawn); `None` when nothing lies that way.
    pub fn step(&self, from: Option<&str>, to: Move) -> Option<String> {
        let at = from
            .and_then(|id| self.nodes.iter().find(|n| n.id == id))
            .or_else(|| {
                let id = self.selected.as_deref()?;
                self.nodes.iter().find(|n| n.id == id)
            })?;
        let column_top = |column: usize| {
            self.nodes
                .iter()
                .filter(|n| n.column == column)
                .min_by_key(|n| n.row)
        };
        let nearest_in = |column: usize| {
            self.nodes
                .iter()
                .filter(|n| n.column == column)
                .min_by_key(|n| (n.row.abs_diff(at.row), n.row))
        };
        let columns: BTreeSet<usize> = self.nodes.iter().map(|n| n.column).collect();
        let found = match to {
            Move::Up => self
                .nodes
                .iter()
                .filter(|n| n.column == at.column && n.row < at.row)
                .max_by_key(|n| n.row),
            Move::Down => self
                .nodes
                .iter()
                .filter(|n| n.column == at.column && n.row > at.row)
                .min_by_key(|n| n.row),
            Move::Left => columns
                .range(..at.column)
                .next_back()
                .and_then(|&c| nearest_in(c)),
            Move::Right => columns
                .range(at.column + 1..)
                .next()
                .and_then(|&c| nearest_in(c)),
            Move::First => columns.first().and_then(|&c| column_top(c)),
            Move::Last => columns.last().and_then(|&c| column_top(c)),
        };
        found.filter(|n| n.id != at.id).map(|n| n.id.clone())
    }
}

/// Where a frame's window sits: its left column, the columns of the whole
/// graph and how many fit the pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub left: usize,
    pub columns: usize,
    pub visible: usize,
}

/// How a frame is drawn beyond its pane: where the window sits, where the
/// frame is shown, whether far closed tickets are hidden and which ticket
/// the cursor is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Draw<'a> {
    /// The left column of a free window; `None` follows the worked tickets.
    pub scroll: Option<usize>,
    pub surface: Surface,
    pub fold: Folding,
    /// The ticket the cursor chose; `None`, or one not drawn, falls back to
    /// the followed ticket, else the first open drawn one.
    pub selected: Option<&'a str>,
}

/// A frame and what the viewer needs from it: the window it drew and, on a
/// live surface, the map the cursor moves over. A too-small pane has neither.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drawn {
    pub frame: Frame,
    pub window: Option<Window>,
    pub nav: Option<Nav>,
}

/// The frame for a pane of `width` x `height`, following the worked tickets
/// and never hiding.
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
        selected: None,
    };
    frame_scrolled(input, width, height, glyphs, draw).map(|drawn| drawn.frame)
}

// holds-until: 2027-03-31 — moved unchanged by t35, grown by the map readability plan (panel, cursor); splitting the function is its own change
/// The frame with its window at `draw.scroll` (a free view, the header says
/// so), or following the worked tickets when it is `None`; the window moves
/// so the selected ticket is in it. A printed frame never hides, is never
/// centred, and has no cursor and no panel.
pub fn frame_scrolled(
    input: &GraphInput,
    width: usize,
    height: usize,
    glyphs: GlyphSet,
    draw: Draw<'_>,
) -> Result<Drawn, LayoutError> {
    if width < MIN_WIDTH || height < MIN_HEIGHT {
        return Ok(Drawn {
            frame: too_small(width, height),
            window: None,
            nav: None,
        });
    }
    let live = draw.surface == Surface::Live;
    let folding = if live { draw.fold } else { Folding::Off };
    let reach = reach_of(input);
    let footer = height >= FOOTER_MIN_HEIGHT;
    // The legend and panel rows are known from the input alone, so they come
    // off the body before the layout.
    let legend = height >= LEGEND_MIN_HEIGHT && has_split(input, folding, &reach);
    let with_panel = live && height >= PANEL_MIN_HEIGHT;
    let body_rows = height
        - 2
        - usize::from(footer)
        - usize::from(legend)
        - if with_panel { PANEL_ROWS } else { 0 };
    let mut laid = layout_folded(input, body_rows, folding, &reach)?;
    if live {
        // Centred over every column, so scrolling never moves it.
        let spare = body_rows.saturating_sub(laid.rows_used());
        laid.shift_down(spare / 2);
    }
    let (visible, node_width) = columns_and_width(width, laid.columns, draw.surface);
    let focus = laid.focus(input, visible);
    let position = |i: usize| laid.placed[i].map(|spot| (spot.column, spot.row));
    // Where a following cursor sits: the anchor, else open work first, so
    // the panel opens on something to do.
    let followed: Option<usize> = focus.anchor.or_else(|| {
        let closed = |i: usize| {
            matches!(
                input.state_of(&input.tickets[i]),
                NodeState::Closed | NodeState::OutOfScope
            )
        };
        laid.drawn()
            .min_by_key(|&(i, s)| (closed(i), s.column, s.row))
            .map(|(i, _)| i)
    });
    let selected: Option<usize> = if live {
        draw.selected
            .and_then(|id| {
                input
                    .tickets
                    .iter()
                    .position(|t| t.id == id)
                    .filter(|&i| laid.placed[i].is_some())
            })
            .or(followed)
    } else {
        None
    };
    let last_left = laid.columns.saturating_sub(visible);
    // A printed frame cannot scroll: it always opens on the focus.
    let mut first = draw
        .scroll
        .filter(|_| live)
        .map(|left| left.min(last_left))
        .unwrap_or(focus.left);
    if let Some((column, _)) = selected.and_then(position) {
        if column < first {
            first = column;
        } else if column >= first + visible {
            first = column + 1 - visible;
        }
    }
    let first = first.min(last_left);
    let end = (first + visible).min(laid.columns);

    let mut grid: Vec<Vec<Option<usize>>> = vec![vec![None; body_rows]; laid.columns];
    for (i, spot) in laid.drawn() {
        if spot.row < body_rows {
            grid[spot.column][spot.row] = Some(i);
        }
    }
    let masks: Vec<Vec<[u8; GUTTER_WIDTH]>> = (first..end.saturating_sub(1))
        .map(|c| gutter_masks(&laid.lanes[c], &laid.placed, body_rows))
        .collect();
    let hidden = laid.placed.iter().filter(|spot| spot.is_none()).count();

    let mut rows = vec![header(
        input,
        width,
        glyphs,
        if live && draw.scroll.is_some() {
            Follow::Free
        } else {
            Follow::Following
        },
        draw.surface,
        hidden,
    )];
    for row in 0..body_rows {
        let mut line = Vec::new();
        for column in first..end {
            match grid[column][row] {
                Some(i) => {
                    let ticket = &input.tickets[i];
                    let state = input.state_of(ticket);
                    line.extend(node_cells(
                        ticket,
                        state,
                        &laid.marks[i],
                        glyphs,
                        if selected == Some(i) {
                            selected_style(state)
                        } else {
                            node_style(state, reach[i])
                        },
                        node_width,
                    ));
                }
                None => line.extend(blank(node_width)),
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
    if laid.columns == 0 && hidden > 0 && body_rows > 0 {
        // Hiding takes only closed tickets, so nothing else is left out.
        let text = match input.tickets.len() {
            1 => format!("the 1 ticket is closed {} c shows it", glyphs.none()),
            count => format!("all {count} tickets closed {} c shows them", glyphs.none()),
        };
        rows[1] = cells(&cut(&text, width, glyphs), Style::Dim);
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
    if with_panel {
        rows.extend(panel(input, selected, width, glyphs));
    }
    if legend {
        rows.push(cells(&glyphs.legend(width), Style::Dim));
    }
    if footer {
        rows.push(cells(
            &glyphs.footer(draw.surface, folding, width),
            Style::Dim,
        ));
    }
    let nav = live.then(|| {
        let mut nodes: Vec<NavNode> = laid
            .drawn()
            .map(|(i, spot)| NavNode {
                id: input.tickets[i].id.clone(),
                column: spot.column,
                row: spot.row,
            })
            .collect();
        nodes.sort_by_key(|n| (n.column, n.row));
        Nav {
            nodes,
            selected: selected.map(|i| input.tickets[i].id.clone()),
            anchor: followed.map(|i| input.tickets[i].id.clone()),
        }
    });
    Ok(Drawn {
        frame: Frame { rows },
        window: Some(Window {
            left: first,
            columns: laid.columns,
            visible,
        }),
        nav,
    })
}
