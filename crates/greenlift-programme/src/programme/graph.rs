//! The ticket graph of one programme as a fixed-size text frame (f190): a
//! pure calculation from tickets, their states and a pane size to styled
//! cells. Columns are dependency depth, left to right; a column taller than
//! the pane spills into sub-columns, so the graph grows only sideways.
//! Nothing here reads a file, the clock or the terminal.

use std::collections::BTreeMap;

pub use super::render::{Cell, Frame, GlyphSet, Style, Tint};

mod paint;

pub use paint::*;

/// The narrowest node, in cells, the last always blank. A printed frame
/// fits as many columns as this width allows, as it always did.
pub const NODE_WIDTH: usize = 24;
/// The live view fits as many columns as this width allows (but never
/// fewer than [`MIN_LIVE_COLUMNS`] that fit at [`NODE_WIDTH`]), then shares
/// the pane out over them.
const PREFERRED_NODE_WIDTH: usize = 36;
/// The widest node; past it the right of the pane stays blank.
const MAX_NODE_WIDTH: usize = 64;
const MIN_LIVE_COLUMNS: usize = 3;
/// Cells between two adjacent columns: a stub, up to [`MAX_LANES`] lanes,
/// a stub and a blank.
pub const GUTTER_WIDTH: usize = 7;
pub const MAX_LANES: usize = 4;
pub const MIN_WIDTH: usize = 40;
pub const MIN_HEIGHT: usize = 6;
/// The footer is the first line dropped in a short pane.
const FOOTER_MIN_HEIGHT: usize = 8;
/// The legend line above the footer needs this many rows.
pub const LEGEND_MIN_HEIGHT: usize = FOOTER_MIN_HEIGHT + 1;
/// The live detail panel needs a pane this tall.
const PANEL_MIN_HEIGHT: usize = 16;
/// The detail panel's rows: a rule, the state line, two name rows and the
/// links line. Fixed, so moving the cursor never re-lays the graph.
const PANEL_ROWS: usize = 5;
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
    /// One entry per input ticket, in the input's order; `None` for a
    /// ticket the layout hides (far closed work, when hiding).
    pub placed: Vec<Option<Placed>>,
    /// Visual columns, spilled sub-columns included.
    pub columns: usize,
    /// `lanes[c]` is the gutter between visual columns `c` and `c + 1`.
    pub lanes: Vec<Vec<Lane>>,
    /// The ids written as `◂id` at the head of a ticket's name, because the
    /// edge from them is not drawn.
    pub marks: Vec<Vec<String>>,
    /// The first column of the unlinked group, when isolated tickets sit
    /// apart from connected ones.
    pub unlinked_from: Option<usize>,
}

impl Layout {
    /// The drawn tickets' indexes.
    pub fn drawn(&self) -> impl Iterator<Item = (usize, Placed)> + '_ {
        self.placed
            .iter()
            .enumerate()
            .filter_map(|(i, spot)| spot.map(|spot| (i, spot)))
    }

    /// The lowest row no drawn ticket reaches.
    fn rows_used(&self) -> usize {
        self.drawn()
            .map(|(_, spot)| spot.row + 1)
            .max()
            .unwrap_or(0)
    }

    /// Every drawn ticket `by` rows lower.
    fn shift_down(&mut self, by: usize) {
        for spot in self.placed.iter_mut().flatten() {
            spot.row += by;
        }
    }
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

/// Whether the tickets a layout draws hold both isolated and connected ones:
/// known before the layout, so the legend row comes off the body first.
fn has_split(input: &GraphInput, folding: Folding, reach: &[Reach]) -> bool {
    drawn_split(
        &isolated_of(&blocker_indexes(input)),
        &hidden_of(input, folding, reach),
    )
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

/// Whether the live view hides far closed tickets (`c` toggles it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Folding {
    Off,
    On,
}

/// Which tickets a layout leaves out: far closed ones, when hiding.
fn hidden_of(input: &GraphInput, folding: Folding, reach: &[Reach]) -> Vec<bool> {
    input
        .tickets
        .iter()
        .zip(reach)
        .map(|(t, r)| {
            folding == Folding::On && *r == Reach::Far && input.state_of(t) == NodeState::Closed
        })
        .collect()
}

/// Whether the drawn tickets hold both isolated and connected ones, which is
/// what sets the isolated ones apart and earns the legend.
fn drawn_split(isolated: &[bool], hidden: &[bool]) -> bool {
    let drawn = || isolated.iter().zip(hidden).filter(|(_, h)| !**h);
    drawn().any(|(i, _)| *i) && drawn().any(|(i, _)| !*i)
}

/// The rows of one column that fits the body: tickets ordered by the mean
/// row of their blockers drawn in the previous column (ties keep the given
/// order), each at that row when it is free, else the nearest free one; a
/// blank row between connected components when the column still fits, but
/// none between two isolated tickets. `wanted` is each member's mean
/// blocker row, if any.
fn spaced_rows(
    members: &[usize],
    wanted: &[Option<usize>],
    component: &[usize],
    isolated: &[bool],
    body_rows: usize,
) -> Vec<(usize, usize)> {
    // A member with no blocker on the left keeps its place after the one before it.
    let mut carry = 0;
    let mut keyed: Vec<(usize, usize)> = members
        .iter()
        .zip(wanted)
        .map(|(&i, want)| {
            carry = want.unwrap_or(carry);
            (carry, i)
        })
        .collect();
    keyed.sort_by_key(|&(row, _)| row);
    let gaps: Vec<usize> = keyed
        .iter()
        .enumerate()
        .map(|(k, &(_, i))| {
            let before = keyed[k.saturating_sub(1)].1;
            usize::from(
                k > 0 && component[i] != component[before] && !(isolated[i] && isolated[before]),
            )
        })
        .collect();
    let spaced = keyed.len() + gaps.iter().sum::<usize>() <= body_rows;
    let gap = |k: usize| if spaced { gaps[k] } else { 0 };
    let mut rows: Vec<usize> = Vec::with_capacity(keyed.len());
    for (k, &(want, _)) in keyed.iter().enumerate() {
        let floor = rows.last().map_or(0, |&above| above + 1 + gap(k));
        rows.push(want.max(floor));
    }
    // Pull up from the bottom whatever ran past the last row.
    let mut limit = body_rows - 1;
    for k in (0..rows.len()).rev() {
        rows[k] = rows[k].min(limit);
        limit = rows[k].saturating_sub(1 + gap(k));
    }
    keyed
        .iter()
        .zip(rows)
        .map(|(&(_, i), row)| (i, row))
        .collect()
}

// holds-until: 2027-03-31 — moved by t35, grown by f218 (column grouping) and the map readability plan (spacing, hiding); splitting the function is its own change
/// Lays the tickets out for a body of `body_rows` lines. Depths come from
/// the whole graph; hiding leaves the far closed tickets out, and the
/// depths left empty take no column. `reach` is [`reach_of`] the same
/// input, computed once per frame by the caller.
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
    // Only far *closed* tickets hide; a far out-of-scope ticket stays drawn, faint.
    let hidden = hidden_of(input, folding, reach);

    // Connected tickets by depth. When the drawn tickets hold both isolated
    // and connected ones, the isolated ones leave the depth columns for a
    // group of their own after the last of them.
    let isolated = isolated_of(&blockers);
    let split = drawn_split(&isolated, &hidden);
    let component = components_of(&blockers);
    let in_columns = |i: usize| !(hidden[i] || split && isolated[i]);
    // Depths renumbered over the drawn tickets, so a depth hiding left empty
    // takes no column and its neighbours stay adjacent.
    let used: std::collections::BTreeSet<usize> = (0..count)
        .filter(|&i| in_columns(i))
        .map(|i| depths[i])
        .collect();
    let rank: BTreeMap<usize, usize> = used.iter().enumerate().map(|(r, &d)| (d, r)).collect();
    let mut groups: Vec<Vec<usize>> = vec![Vec::new(); rank.len()];
    let mut unlinked: Vec<usize> = Vec::new();
    let mut in_id_order: Vec<usize> = (0..count).collect();
    in_id_order.sort_by_key(|&i| id_order(ids[i]));
    // With a split, the lowest id of each component orders the chains within
    // a depth; an isolated ticket is a component of its own, so the unlinked
    // group stays in id order. Without one the order is id order.
    if split {
        let mut order: BTreeMap<usize, usize> = BTreeMap::new();
        for &i in &in_id_order {
            let next = order.len();
            order.entry(component[i]).or_insert(next);
        }
        in_id_order.sort_by_key(|&i| (order[&component[i]], id_order(ids[i])));
    }
    for i in in_id_order {
        if hidden[i] {
            continue;
        }
        if in_columns(i) {
            groups[rank[&depths[i]]].push(i);
        } else {
            unlinked.push(i);
        }
    }
    let mut placed: Vec<Option<Placed>> = vec![None; count];
    let mut unlinked_from = None;
    let mut columns = 0;
    let unlinked_group = split.then_some((0, unlinked, true));
    let all = groups
        .into_iter()
        .enumerate()
        .map(|(depth, members)| (depth, members, false))
        .chain(unlinked_group);
    for (depth, members, is_unlinked) in all {
        if is_unlinked {
            unlinked_from = Some(columns);
        }
        if members.is_empty() {
            continue;
        }
        if is_unlinked || members.len() > body_rows {
            // A tall column spills into sub-columns, packed; so does the
            // unlinked group, whose tickets share no row with anything.
            for (position, &i) in members.iter().enumerate() {
                placed[i] = Some(Placed {
                    depth,
                    column: columns + position / body_rows,
                    row: position % body_rows,
                });
            }
            columns += members.len().div_ceil(body_rows);
            continue;
        }
        let wanted: Vec<Option<usize>> = members
            .iter()
            .map(|&i| {
                let rows: Vec<usize> = blockers[i]
                    .iter()
                    .filter_map(|&b| placed[b])
                    .filter(|spot| spot.column + 1 == columns)
                    .map(|spot| spot.row)
                    .collect();
                // The mean, a half rounded up the pane, so a join sits on
                // its upper blocker's row.
                (!rows.is_empty()).then(|| {
                    let n = rows.len();
                    (2 * rows.iter().sum::<usize>() + n - 1) / (2 * n)
                })
            })
            .collect();
        for (i, row) in spaced_rows(&members, &wanted, &component, &isolated, body_rows) {
            placed[i] = Some(Placed {
                depth,
                column: columns,
                row,
            });
        }
        columns += 1;
    }

    let mut lanes: Vec<Vec<Lane>> = vec![Vec::new(); columns.saturating_sub(1)];
    let mut marks: Vec<Vec<String>> = vec![Vec::new(); count];
    let mut targets: Vec<(usize, Placed)> = (0..count)
        .filter_map(|i| placed[i].map(|spot| (i, spot)))
        .collect();
    targets.sort_by_key(|&(_, spot)| (spot.column, spot.row));
    for (target, at) in targets {
        let mut drawn: Vec<usize> = Vec::new();
        for &source in &blockers[target] {
            // A hidden blocker is far closed work: no edge and no mark.
            let Some(from) = placed[source] else {
                continue;
            };
            let adjacent = from.depth + 1 == at.depth && from.column + 1 == at.column;
            if adjacent {
                if !drawn.iter().any(|&d| placed[d] == Some(from)) {
                    drawn.push(source);
                }
            } else {
                marks[target].push(short_id(ids[source]).to_string());
            }
        }
        if drawn.is_empty() {
            continue;
        }
        let gutter = at.column - 1;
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
        let with_state = |want: fn(NodeState) -> bool| {
            let mut found: Vec<(usize, Placed)> = self
                .drawn()
                .filter(|&(i, _)| want(input.state_of(&input.tickets[i])))
                .collect();
            found.sort_by_key(|&(_, spot)| (spot.column, spot.row));
            found
        };
        let worked = with_state(|s| matches!(s, NodeState::Worked { .. }));
        let followed = if worked.is_empty() {
            // A ready ticket of the unlinked group is not followed: the
            // window opens on the chains, which that group follows.
            let unlinked = self.unlinked_from.unwrap_or(usize::MAX);
            with_state(|s| matches!(s, NodeState::Ready))
                .into_iter()
                .filter(|&(_, spot)| spot.column < unlinked)
                .take(1)
                .collect()
        } else {
            worked
        };
        let Some(&(anchor, _)) = followed.first() else {
            return Focus {
                anchor: None,
                left: 0,
            };
        };
        let columns: Vec<usize> = followed.iter().map(|&(_, spot)| spot.column).collect();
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
            NODE_WIDTH,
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
        let depths: Vec<usize> = laid
            .placed
            .iter()
            .map(|p| p.expect("drawn").depth)
            .collect();
        let columns: Vec<usize> = laid
            .placed
            .iter()
            .map(|p| p.expect("drawn").column)
            .collect();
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
            .map(|p| p.expect("drawn"))
            .map(|p| (p.depth, p.column, p.row))
            .collect();
        assert_eq!(at, [(0, 0, 0), (1, 1, 0), (1, 1, 1), (2, 2, 0)]);
    }

    #[test]
    fn a_blocker_in_another_programme_is_ignored() {
        let g = input(vec![ticket("a", NodeState::Ready, &["elsewhere-t9"])]);
        let laid = layout(&g, 9).expect("lays out");
        assert_eq!(laid.placed[0].expect("drawn").depth, 0);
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
            .map(|p| p.expect("drawn"))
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
        assert!(text(&g, 100, 12, GlyphSet::Unicode).contains("◂a name of c-long-slug"));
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
        let row = out.lines().nth(1).expect("node row");
        assert!(
            row.starts_with("● c2 name of c2 ") && row.ends_with(" 14m"),
            "{out}"
        );
        assert_eq!(row.chars().count(), 39, "one column takes the pane: {out}");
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
        let counts = out.lines().rev().nth(1).expect("counts line");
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
        let node = |width| -> String {
            node_cells(
                &g.tickets[0],
                WORKED,
                &[],
                GlyphSet::Unicode,
                Style::Green,
                width,
            )
            .iter()
            .map(|c| c.ch)
            .collect()
        };
        assert_eq!(node(NODE_WIDTH), "● t12 pause one pr… 14m ");
        let wide = node(MAX_NODE_WIDTH);
        assert!(
            wide.starts_with("● t12 pause one programme without stopping the others "),
            "{wide}"
        );
        assert!(wide.ends_with("14m "), "{wide}");
        assert_eq!(wide.chars().count(), MAX_NODE_WIDTH);
        // A pane of 100 shares itself out over the one column, up to the cap.
        let out = text(&g, 100, 12, GlyphSet::Ascii);
        let row = out.lines().nth(1).expect("node row");
        assert!(
            row.starts_with("* t12 pause one programme without stopping the others"),
            "{row}"
        );
        assert_eq!(row.chars().count(), MAX_NODE_WIDTH - 1);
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
        // Wide enough for the unlinked group, where the out-of-scope b sits.
        let unicode = text(&g, 140, 12, GlyphSet::Unicode);
        for glyph in ['✓', '×', '●', '◆', '◐', '·'] {
            assert!(unicode.contains(glyph), "{glyph}: {unicode}");
        }
        let ascii = text(&g, 140, 12, GlyphSet::Ascii);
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
                selected: None,
            },
        )
        .expect("lays out")
        .frame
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
            selected: None,
        };
        let printed = frame_scrolled(&g, 240, 14, GlyphSet::Unicode, draw)
            .expect("lays out")
            .frame
            .to_text();
        assert!(
            printed.contains("✓ s1 ") && printed.contains("✓ s2 "),
            "{printed}"
        );
        let live = live_text(&g, 240, 14, GlyphSet::Unicode);
        assert!(!live.contains("✓ s1 ") && !live.contains("✓ c0 "), "{live}");
    }

    #[test]
    fn far_closed_nodes_are_faint_and_near_ones_dim() {
        let g = fold_demo();
        let frame = frame_scrolled(
            &g,
            200,
            14,
            GlyphSet::Unicode,
            Draw {
                scroll: None,
                surface: Surface::Printed,
                fold: Folding::Off,
                selected: None,
            },
        )
        .expect("lays out")
        .frame;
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
        let line = out.lines().rev().nth(1).expect("summary");
        assert!(line.ends_with("◐6 ✓12 18 cols ›"), "{line}");
        assert!(!line.contains('‹'), "{line}");
        let mut middle = wide(20);
        middle.tickets[0].state = NodeState::Closed;
        middle.tickets[10].state = WORKED;
        let out = text(&middle, 100, 12, GlyphSet::Unicode);
        let line = out.lines().rev().nth(1).expect("summary");
        assert!(line.starts_with("‹ ") && line.ends_with('›'), "{line}");
        let narrow = text(&middle, 40, 12, GlyphSet::Unicode);
        let line = narrow.lines().rev().nth(1).expect("summary");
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
        let line = out.lines().rev().nth(1).expect("summary");
        assert!(line.ends_with(">>"), "{line}");
    }

    #[test]
    fn the_footer_reads_show_closed_while_hiding() {
        let g = fold_demo();
        assert!(live_text(&g, 100, 12, GlyphSet::Unicode).contains("c show closed"));
        let printed = text(&g, 100, 12, GlyphSet::Unicode);
        assert!(printed.contains("←→ scroll  f follow"), "{printed}");
        assert!(
            !printed.contains("c show closed") && !printed.contains("c hide closed"),
            "a printed frame cannot hide"
        );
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
                        let frame = frame_scrolled(
                            &g,
                            width,
                            height,
                            glyphs,
                            Draw {
                                scroll: None,
                                surface: Surface::Live,
                                fold,
                                selected: None,
                            },
                        )
                        .expect("lays out")
                        .frame;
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

    /// A map with only connected tickets, or only isolated ones, prints
    /// with no legend: two columns of 80 share the pane, 36 cells a node.
    #[test]
    fn a_map_with_no_split_prints_with_no_legend() {
        let blank = "";
        let mut connected = vec![
            "demo *0 working +0 ready v0 closed ? keys",
            ". c0 name of c0                     ------ . c1 name of c1",
        ];
        connected.extend([blank; 8]);
        let hidden = format!("{}.1 1 cols >>", " ".repeat(68));
        connected.extend([hidden.as_str(), "<> scroll  f follow  q quit"]);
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
        let columns: Vec<usize> = laid
            .placed
            .iter()
            .map(|p| p.expect("drawn").column)
            .collect();
        assert_eq!(columns, [0, 1, 2, 3, 3, 3, 3]);
        assert_eq!(laid.unlinked_from, Some(3));
        assert!(laid.lanes[2].is_empty(), "no lane into the unlinked group");
        let rows: Vec<usize> = laid.placed.iter().map(|p| p.expect("drawn").row).collect();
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
        assert_eq!(laid.placed[3].expect("drawn").column, 3);
    }

    #[test]
    fn chains_sharing_depths_keep_their_rows_together() {
        // Components: {a1, b2} and {b1, a2}, plus an isolated z9 for the
        // split. By id alone depth 1 reads a2, b2; by component the chain of
        // a1 comes first: b2, a2.
        let g = input(vec![
            ticket("a1", NodeState::Closed, &[]),
            ticket("b1", NodeState::Closed, &[]),
            ticket("a2", NodeState::Ready, &["b1"]),
            ticket("b2", NodeState::Ready, &["a1"]),
            ticket("z9", NodeState::Ready, &[]),
        ]);
        let laid = layout(&g, 9).expect("lays out");
        let row = |at: usize| laid.placed[at].expect("drawn").row;
        // A blank row between the two chains; each child on its blocker's row.
        assert_eq!((row(0), row(1)), (0, 2));
        assert_eq!((row(3), row(2)), (0, 2));
    }

    #[test]
    fn each_child_sits_on_its_blockers_row() {
        // The same two chains with no isolated ticket: each child takes its
        // blocker's row, whatever the id order says.
        let g = input(vec![
            ticket("a1", NodeState::Closed, &[]),
            ticket("b1", NodeState::Closed, &[]),
            ticket("a2", NodeState::Ready, &["b1"]),
            ticket("b2", NodeState::Ready, &["a1"]),
        ]);
        let laid = layout(&g, 9).expect("lays out");
        let row = |at: usize| laid.placed[at].expect("drawn").row;
        assert_eq!((row(0), row(1)), (0, 2));
        assert_eq!((row(2), row(3)), (row(1), row(0)));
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
    fn a_scrolled_frame_counts_the_hidden_unlinked_group() {
        let g = split_map(6);
        let draw = Draw {
            scroll: Some(0),
            surface: Surface::Printed,
            fold: Folding::Off,
            selected: None,
        };
        let drawn = frame_scrolled(&g, 40, 12, GlyphSet::Ascii, draw).expect("frame");
        let (frame, window) = (drawn.frame, drawn.window.expect("window"));
        assert!(window.columns > window.visible);
        let out = frame.to_text();
        // 3 chain columns, one per window of 1; i0..i5 sit in the hidden group.
        assert!(out.contains("cols >>"), "{out}");
        let summary = out
            .lines()
            .find(|l| l.contains("cols >>"))
            .expect("summary");
        assert!(summary.contains(".7"), "a3 and the six unlinked: {summary}");
    }

    fn live_draw(selected: Option<&str>) -> Draw<'_> {
        Draw {
            scroll: None,
            surface: Surface::Live,
            fold: Folding::On,
            selected,
        }
    }

    #[test]
    fn the_column_count_and_node_width_follow_the_pane() {
        // (width, live, printed) for a layout of 10 columns.
        for (width, live, printed) in [
            (40, (1, 40), (1, 40)),
            (76, (2, 34), (2, 34)),
            (100, (3, 28), (3, 28)),
            (200, (4, 44), (6, 27)),
        ] {
            assert_eq!(
                columns_and_width(width, 10, Surface::Live),
                live,
                "live {width}"
            );
            assert_eq!(
                columns_and_width(width, 10, Surface::Printed),
                printed,
                "printed {width}"
            );
        }
        // Fewer columns than fit share the pane out, up to the widest node.
        assert_eq!(columns_and_width(200, 2, Surface::Live), (2, 64));
        assert_eq!(columns_and_width(80, 1, Surface::Live), (1, 64));
    }

    #[test]
    fn a_live_graph_is_centred_and_a_printed_one_starts_at_the_top() {
        let graph = chain(3, &[(2, NodeState::Ready)]);
        let live = frame_scrolled(&graph, 120, 30, GlyphSet::Unicode, live_draw(None))
            .expect("lays out")
            .frame
            .to_text();
        let first_node = live.lines().position(|l| l.contains("c0")).expect("c0");
        // 30 rows: header, 22 body rows, summary, panel (5) and footer.
        assert_eq!(first_node, 1 + 21 / 2, "{live}");
        let printed = text(&graph, 120, 30, GlyphSet::Unicode);
        assert_eq!(printed.lines().position(|l| l.contains("c0")), Some(1));
    }

    #[test]
    fn a_column_without_room_for_gaps_packs_and_a_tall_one_spills() {
        // Three chains of two: column 0 wants a gap between each chain.
        let mut tickets = Vec::new();
        for n in 0..3 {
            tickets.push(ticket(&format!("r{n}"), NodeState::Closed, &[]));
            tickets.push(ticket(
                &format!("s{n}"),
                NodeState::Ready,
                &[format!("r{n}").as_str()],
            ));
        }
        let graph = input(tickets);
        let rows = |body: usize| -> Vec<usize> {
            let laid = layout(&graph, body).expect("lays out");
            (0..3)
                .map(|n| laid.placed[2 * n].expect("drawn").row)
                .collect()
        };
        assert_eq!(rows(9), [0, 2, 4], "a blank row between chains");
        assert_eq!(rows(4), [0, 1, 2], "no room for the gaps: packed");
        let laid = layout(&graph, 2).expect("lays out");
        assert_eq!(laid.columns, 4, "a column of three spills into two");
    }

    #[test]
    fn hiding_leaves_far_closed_work_out_and_keeps_columns_adjacent() {
        // c0..c3 far, c4 near, o5 open: hiding draws c4 and o5 only, in
        // columns 0 and 1, with the lane between them.
        let graph = fold_demo();
        let on = folded(&graph, Folding::On).expect("lays out");
        let drawn: Vec<usize> = on.drawn().map(|(i, _)| i).collect();
        assert_eq!(drawn, [4, 5]);
        assert_eq!(on.columns, 2);
        assert_eq!(on.lanes[0].len(), 1);
        assert!(on.marks[4].is_empty(), "a hidden blocker leaves no mark");
        let off = folded(&graph, Folding::Off).expect("lays out");
        assert_eq!(off.drawn().count(), 6);
        let live = live_text(&graph, 120, 20, GlyphSet::Unicode);
        assert!(live.contains("✓5 closed (4 hidden)"), "{live}");
        assert!(live.contains("c show closed"), "{live}");
    }

    #[test]
    fn a_programme_with_only_far_closed_work_says_so() {
        let graph = input(vec![
            ticket("a", NodeState::Closed, &[]),
            ticket("b", NodeState::Closed, &["a"]),
        ]);
        let live = live_text(&graph, 80, 20, GlyphSet::Unicode);
        assert!(
            live.contains("all 2 tickets closed — c shows them"),
            "{live}"
        );
        let ascii = live_text(&graph, 80, 20, GlyphSet::Ascii);
        assert!(
            ascii.contains("all 2 tickets closed - c shows them"),
            "{ascii}"
        );
    }

    #[test]
    fn the_footer_drops_whole_hints_and_keeps_keys_and_quit() {
        for glyphs in [GlyphSet::Unicode, GlyphSet::Ascii] {
            let full = glyphs.footer(Surface::Live, Folding::On, 200);
            assert!(
                full.contains("Home End") && full.contains("c show closed"),
                "{full}"
            );
            let forty = glyphs.footer(Surface::Live, Folding::On, 40);
            assert!(forty.ends_with("? keys  q quit"), "{forty}");
            assert!(forty.chars().count() <= 40, "{forty}");
            assert!(!forty.contains("Home"), "{forty}");
            let tight = glyphs.footer(Surface::Live, Folding::Off, 14);
            assert_eq!(tight, "? keys  q quit");
        }
        assert!(GlyphSet::Ascii
            .footer(Surface::Live, Folding::On, 200)
            .is_ascii());
        let printed = GlyphSet::Unicode.footer(Surface::Printed, Folding::On, 200);
        assert!(
            !printed.contains('c') || !printed.contains("closed"),
            "{printed}"
        );
    }

    fn nav_of(graph: &GraphInput, selected: Option<&str>) -> Nav {
        frame_scrolled(graph, 200, 30, GlyphSet::Unicode, live_draw(selected))
            .expect("lays out")
            .nav
            .expect("live nav")
    }

    #[test]
    fn the_cursor_moves_over_every_drawn_node() {
        // a feeds b and c (one column), both feed d.
        let graph = input(vec![
            ticket("a", NodeState::Ready, &[]),
            ticket("b", NodeState::Blocked, &["a"]),
            ticket("c", NodeState::Blocked, &["a"]),
            ticket("d", NodeState::Blocked, &["b", "c"]),
        ]);
        let nav = nav_of(&graph, None);
        assert_eq!(nav.selected.as_deref(), Some("a"), "the anchor is selected");
        let step = |from: &str, to| nav.step(Some(from), to);
        assert_eq!(step("a", Move::Right).as_deref(), Some("b"));
        assert_eq!(step("b", Move::Down).as_deref(), Some("c"));
        assert_eq!(step("c", Move::Up).as_deref(), Some("b"));
        assert_eq!(step("c", Move::Right).as_deref(), Some("d"));
        assert_eq!(step("d", Move::Left).as_deref(), Some("b"));
        assert_eq!(step("d", Move::First).as_deref(), Some("a"));
        assert_eq!(step("a", Move::Last).as_deref(), Some("d"));
        assert_eq!(step("a", Move::Left), None, "nothing that way");
        assert_eq!(step("b", Move::Up), None);
        // Two moves before any redraw each take a step.
        let first = step("a", Move::Right).expect("b");
        assert_eq!(nav.step(Some(&first), Move::Down).as_deref(), Some("c"));
        // A selection that is not drawn starts from the drawn one.
        assert_eq!(nav.step(Some("gone"), Move::Right).as_deref(), Some("b"));
    }

    #[test]
    fn the_selection_is_reversed_and_the_window_follows_it() {
        let graph = chain(12, &[(0, WORKED)]);
        let drawn = frame_scrolled(&graph, 100, 30, GlyphSet::Unicode, live_draw(Some("c11")))
            .expect("lays out");
        let window = drawn.window.expect("window");
        assert_eq!(
            window.left + window.visible,
            window.columns,
            "scrolled to c11"
        );
        let row = drawn
            .frame
            .rows
            .iter()
            .find(|r| r.iter().map(|c| c.ch).collect::<String>().contains("c11"))
            .expect("c11 drawn");
        let chars: Vec<char> = row.iter().map(|c| c.ch).collect();
        let needle: Vec<char> = "· c11".chars().collect();
        let at = chars
            .windows(needle.len())
            .position(|w| w == needle)
            .expect("c11 node");
        assert_eq!(row[at].style, Style::Selected(Tint::Plain));
        // A selected worked ticket keeps its green.
        let anchor =
            frame_scrolled(&graph, 100, 30, GlyphSet::Unicode, live_draw(None)).expect("lays out");
        // Row 0 is the header, whose working count is green too.
        let row = &anchor.frame.rows[1..]
            .iter()
            .find(|r| r.iter().any(|c| c.ch == '●'))
            .expect("c0");
        let at = row.iter().position(|c| c.ch == '●').expect("glyph");
        assert_eq!(row[at].style, Style::Selected(Tint::Green));
        // A selected id no longer drawn falls back to the anchor.
        assert_eq!(nav_of(&graph, Some("nope")).selected.as_deref(), Some("c0"));
    }

    #[test]
    fn with_no_anchor_the_cursor_opens_on_open_work() {
        // Nothing worked or ready: the closed top-left node is passed over.
        let graph = input(vec![
            ticket("a", NodeState::Closed, &[]),
            ticket("b", NodeState::Held, &[]),
            ticket("c", NodeState::Blocked, &["a"]),
        ]);
        // b, unlinked, sits right of the chains; c is the first open node.
        let nav = nav_of(&graph, None);
        assert_eq!(nav.selected.as_deref(), Some("c"));
        // A following cursor steps from there too, after `f` on a chosen a.
        assert_eq!(nav_of(&graph, Some("a")).anchor.as_deref(), Some("c"));
    }

    #[test]
    fn each_state_has_its_own_style() {
        assert_eq!(style_of(WORKED), Style::Green);
        assert_eq!(style_of(NodeState::Ready), Style::Cyan);
        assert_eq!(style_of(NodeState::Held), Style::Yellow);
        assert_eq!(style_of(NodeState::Blocked), Style::Plain);
        assert_eq!(style_of(NodeState::Closed), Style::Dim);
        assert_eq!(node_style(NodeState::Closed, Reach::Far), Style::Faint);
        assert_eq!(
            selected_style(NodeState::Held),
            Style::Selected(Tint::Yellow)
        );
    }

    #[test]
    fn a_short_header_drops_the_hidden_count_then_cuts_the_slug() {
        // The plan's header: 2 working, 11 ready, 8 held, 289 closed.
        let states: Vec<(usize, NodeState)> = (0..310)
            .map(|i| match i {
                0..2 => (i, WORKED),
                2..13 => (i, NodeState::Ready),
                13..21 => (i, NodeState::Held),
                _ => (i, NodeState::Closed),
            })
            .collect();
        let mut graph = input(
            chain(310, &states)
                .tickets
                .into_iter()
                .map(|mut ticket| {
                    ticket.blocked_by.clear();
                    ticket
                })
                .collect(),
        );
        graph.slug = "agents-many-nodes".to_string();
        let text = |graph: &GraphInput, width| -> String {
            header(
                graph,
                width,
                GlyphSet::Unicode,
                Follow::Free,
                Surface::Live,
                30,
            )
            .iter()
            .map(|cell| cell.ch)
            .collect()
        };
        let narrow = text(&graph, 80);
        assert!(narrow.contains("free · f to follow ? keys"), "{narrow}");
        assert!(!narrow.contains("hidden"), "{narrow}");
        assert!(narrow.starts_with("agents-many-… ●2 working"), "{narrow}");
        assert_eq!(narrow.chars().count(), 80, "{narrow}");
        let wide = text(&graph, 200);
        assert!(wide.starts_with("agents-many-nodes ●2 working"), "{wide}");
        assert!(wide.contains("(30 hidden) free · f to follow"), "{wide}");
        // A paused map keeps saying so: only the name is cut.
        graph.paused = true;
        let paused = text(&graph, 80);
        assert!(paused.contains("… paused ●2 working"), "{paused}");
        assert!(paused.contains("free · f to follow ? keys"), "{paused}");
        assert_eq!(paused.chars().count(), 80, "{paused}");
    }

    #[test]
    fn a_forty_column_header_keeps_the_state_and_a_way_to_follow() {
        let mut graph = chain(12, &[(1, NodeState::Held)]);
        graph.slug = "a-programme-name-of-thirty-chars".to_string();
        graph.paused = true;
        let text = |follow| -> String {
            header(&graph, 40, GlyphSet::Unicode, follow, Surface::Live, 30)
                .iter()
                .map(|cell| cell.ch)
                .collect()
        };
        let following = text(Follow::Following);
        assert!(following.contains(" paused idle"), "{following}");
        assert!(following.ends_with("? keys"), "{following}");
        let free = text(Follow::Free);
        assert!(free.contains(" paused idle"), "{free}");
        assert!(free.contains("f follow ? keys"), "{free}");
        assert!(free.chars().count() <= 40, "{free}");
    }

    #[test]
    fn a_map_of_one_closed_ticket_says_so_in_the_singular() {
        let graph = input(vec![ticket("a", NodeState::Closed, &[])]);
        let text = live_text(&graph, 80, 20, GlyphSet::Unicode);
        assert!(text.contains("the 1 ticket is closed"), "{text}");
    }

    #[test]
    fn the_panel_names_the_ticket_in_full_and_its_links() {
        let mut graph = input(vec![
            ticket("t1-base", NodeState::Closed, &[]),
            ticket("t2-other", NodeState::Ready, &[]),
            ticket("t3-the-one", NodeState::Ready, &["t1-base", "t2-other"]),
            ticket("t4-after", NodeState::Blocked, &["t3-the-one"]),
        ]);
        graph.tickets[2].name =
            "a name long enough to need two rows of a forty cell pane to be read".to_string();
        for glyphs in [GlyphSet::Unicode, GlyphSet::Ascii] {
            let rows = panel(&graph, Some(2), 40, glyphs);
            assert_eq!(rows.len(), PANEL_ROWS);
            let text: Vec<String> = rows
                .iter()
                .map(|r| r.iter().map(|c| c.ch).collect::<String>())
                .collect();
            assert!(text[0].contains(" t3 "), "{text:?}");
            assert!(
                text[1].contains("ready") && text[1].contains("t3-the-one"),
                "{text:?}"
            );
            let name = format!("{} {}", text[2].trim(), text[3].trim());
            assert_eq!(name, graph.tickets[2].name, "{text:?}");
            assert!(
                text[4].contains("blocked by:") && text[4].contains("blocks: t4"),
                "{text:?}"
            );
            assert!(text[4].contains("t2"), "{text:?}");
            if glyphs == GlyphSet::Ascii {
                assert!(text.iter().all(|l| l.is_ascii()), "{text:?}");
                assert!(
                    text[4].contains("vt1"),
                    "a closed blocker is marked: {text:?}"
                );
            }
        }
        // A name past two rows is cut, and the panel keeps its height.
        graph.tickets[2].name = "word ".repeat(40);
        let rows = panel(&graph, Some(2), 40, GlyphSet::Unicode);
        assert_eq!(rows.len(), PANEL_ROWS);
        let second: String = rows[3].iter().map(|c| c.ch).collect();
        assert!(second.ends_with('…'), "{second}");
        // No panel below 16 rows; one at 16.
        let short = live_text(&graph, 80, 15, GlyphSet::Unicode);
        assert!(!short.contains("blocked by:"), "{short}");
        let tall = live_text(&graph, 80, 16, GlyphSet::Unicode);
        assert!(tall.contains("blocked by:"), "{tall}");
        assert_eq!(tall.lines().count(), 16, "{tall}");
    }

    #[test]
    fn long_words_wrap_inside_and_short_ones_between() {
        assert_eq!(wrap("one two three", 7), ["one two", "three"]);
        assert_eq!(wrap("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(wrap("", 4), Vec::<String>::new());
    }
}
