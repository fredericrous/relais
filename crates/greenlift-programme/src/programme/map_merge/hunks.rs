use super::{Entry, Kind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Direction {
    Newest,
    Oldest,
    Unknown,
}

pub(super) fn dates(entries: &[Entry]) -> Vec<&str> {
    entries.iter().filter_map(|e| e.date.as_deref()).collect()
}

pub(super) fn direction_of(dated: &[&str]) -> Option<Direction> {
    if dated.len() < 2 {
        None
    } else if dated.windows(2).all(|w| w[0] >= w[1]) {
        Some(Direction::Newest)
    } else if dated.windows(2).all(|w| w[0] <= w[1]) {
        Some(Direction::Oldest)
    } else {
        Some(Direction::Unknown)
    }
}

pub(super) fn direction(base: &[Entry], a: &[Entry], b: &[Entry]) -> Direction {
    let richer = if dates(b).len() > dates(a).len() {
        b
    } else {
        a
    };
    direction_of(&dates(base))
        .or_else(|| direction_of(&dates(richer)))
        .unwrap_or(Direction::Unknown)
}

/// The pairs of entries two lists share, in order, by token.
pub(super) fn shared(base: &[Entry], side: &[Entry]) -> Vec<(usize, usize)> {
    let (base_len, side_len) = (base.len(), side.len());
    let mut longest = vec![vec![0u32; side_len + 1]; base_len + 1];
    for i in (0..base_len).rev() {
        for j in (0..side_len).rev() {
            longest[i][j] = if base[i].token == side[j].token {
                longest[i + 1][j + 1] + 1
            } else {
                longest[i + 1][j].max(longest[i][j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut pairs = Vec::new();
    while i < base_len && j < side_len {
        if base[i].token == side[j].token {
            pairs.push((i, j));
            i += 1;
            j += 1;
        } else if longest[i + 1][j] >= longest[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    pairs
}

/// What one side did to the base entries `start..end`: it replaced them
/// with `repl`. An addition has `start == end`.
#[derive(Debug, Clone)]
pub(super) struct Hunk {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) repl: Vec<Entry>,
}

impl Hunk {
    pub(super) fn is_insert(&self) -> bool {
        self.start == self.end
    }

    pub(super) fn same_as(&self, other: &Self) -> bool {
        self.start == other.start
            && self.end == other.end
            && self.repl.len() == other.repl.len()
            && self
                .repl
                .iter()
                .zip(&other.repl)
                .all(|(x, y)| x.text == y.text)
    }
}

pub(super) fn hunks(base: &[Entry], side: &[Entry]) -> Vec<Hunk> {
    let unchanged = shared(base, side)
        .into_iter()
        .filter(|&(i, j)| base[i].text == side[j].text);
    let mut out = Vec::new();
    let (mut next_base, mut next_side) = (0, 0);
    for (i, j) in unchanged.chain(std::iter::once((base.len(), side.len()))) {
        if next_base < i || next_side < j {
            out.push(Hunk {
                start: next_base,
                end: i,
                repl: side[next_side..j].to_vec(),
            });
        }
        next_base = i + 1;
        next_side = j + 1;
    }
    out
}

pub(super) struct Context<'a> {
    pub(super) kind: Kind,
    pub(super) base: &'a [Entry],
    pub(super) direction: Direction,
}

impl Context<'_> {
    pub(super) fn interact(&self, a_hunk: &Hunk, b_hunk: &Hunk) -> bool {
        let overlap = a_hunk.start < b_hunk.end && b_hunk.start < a_hunk.end;
        let same_gap = a_hunk.is_insert() && b_hunk.is_insert() && a_hunk.start == b_hunk.start;
        let boundary = |ins: &Hunk, rep: &Hunk| {
            ins.is_insert() && !rep.is_insert() && (ins.start == rep.start || ins.start == rep.end)
        };
        overlap || same_gap || boundary(a_hunk, b_hunk) || boundary(b_hunk, a_hunk)
    }

    pub(super) fn conflict(&self, a_hunk: &Hunk, b_hunk: &Hunk) -> String {
        let at = a_hunk
            .start
            .max(b_hunk.start)
            .min(self.base.len().saturating_sub(1));
        let label = self.base.get(at).map_or("", |e| e.label.as_str());
        match self.kind {
            Kind::Decisions => format!("entry {label} changed on both sides"),
            Kind::Handoff => {
                let all = |h: &Hunk| h.start == 0 && h.end == self.base.len();
                if self.base.len() >= 2 && all(a_hunk) && all(b_hunk) {
                    "both sides replaced the handoff".to_string()
                } else {
                    format!("handoff entry {label} changed on both sides")
                }
            }
        }
    }

    /// The hunk both sides make together, or the reason they cannot.
    pub(super) fn resolve(&self, a_hunk: &Hunk, b_hunk: &Hunk) -> Result<Hunk, String> {
        if a_hunk.same_as(b_hunk) {
            return Ok(a_hunk.clone());
        }
        let overlap = a_hunk.start < b_hunk.end && b_hunk.start < a_hunk.end;
        if overlap {
            return Err(self.conflict(a_hunk, b_hunk));
        }
        let start = a_hunk.start.min(b_hunk.start);
        let end = a_hunk.end.max(b_hunk.end);
        let a_first = if a_hunk.is_insert() && b_hunk.is_insert() {
            true
        } else if a_hunk.is_insert() {
            a_hunk.start == b_hunk.start
        } else {
            b_hunk.start != a_hunk.start
        };
        // An entry both sides wrote, beside other changes (row 2 beyond
        // two identical runs, which `same_as` took above): no corpus merge
        // shows one, so it is refused rather than kept once or twice.
        let both_wrote = b_hunk
            .repl
            .iter()
            .find(|entry| a_hunk.repl.iter().any(|other| other.text == entry.text));
        if let Some(entry) = both_wrote {
            return Err(format!("entry {} added on both sides", entry.label));
        }
        let b_run: Vec<Entry> = b_hunk.repl.clone();
        let repl = match self.kind {
            Kind::Decisions if a_first => [a_hunk.repl.clone(), b_run].concat(),
            Kind::Decisions => [b_run, a_hunk.repl.clone()].concat(),
            Kind::Handoff => {
                let at = if a_hunk.is_insert() {
                    a_hunk.start
                } else {
                    b_hunk.start
                };
                // Which run is new entries, when only one is: on a date
                // tie it goes to the newer end of the log, above or below
                // the entries the other side rewrote.
                let a_new =
                    (a_hunk.is_insert() != b_hunk.is_insert()).then_some(a_hunk.is_insert());
                self.by_date(&a_hunk.repl, &b_run, at, a_new)?
            }
        };
        Ok(Hunk { start, end, repl })
    }

    pub(super) fn by_date(
        &self,
        a: &[Entry],
        b: &[Entry],
        at: usize,
        a_new: Option<bool>,
    ) -> Result<Vec<Entry>, String> {
        if a.is_empty() || b.is_empty() {
            return Ok([a, b].concat());
        }
        if let Some(undated) = a.iter().chain(b).find(|e| e.date.is_none()) {
            return Err(format!(
                "handoff entry {} has no date; order unknown",
                undated.label
            ));
        }
        // Entries both sides added at one place (a_new is None) merge only
        // where the corpus shows it: a newest-first log, or a log of
        // unknown direction at its start (rows 6 and 8). An oldest-first
        // log, or the end of an unknown one (row 7, row 8's other half),
        // has no corpus merge and is refused. New entries on one side
        // beside the other side's rewrite (row 9) are placed by date in any
        // known direction, and at either end of an unknown log.
        let both_added = a_new.is_none();
        let direction = match self.direction {
            Direction::Unknown if at == 0 => Direction::Newest,
            Direction::Unknown if at == self.base.len() && !both_added => Direction::Oldest,
            Direction::Unknown => return Err("handoff order unknown".to_string()),
            Direction::Oldest if both_added => {
                return Err(
                    "handoff entries added at one place on both sides of an oldest-first log"
                        .to_string(),
                )
            }
            Direction::Newest => Direction::Newest,
            Direction::Oldest => Direction::Oldest,
        };
        let (mut i, mut j) = (0, 0);
        let mut out = Vec::new();
        while i < a.len() && j < b.len() {
            let newest = direction == Direction::Newest;
            let take_a = if a[i].date == b[j].date {
                match a_new {
                    Some(true) => newest,
                    Some(false) | None => !newest,
                }
            } else if newest {
                a[i].date > b[j].date
            } else {
                a[i].date < b[j].date
            };
            if take_a {
                out.push(a[i].clone());
                i += 1;
            } else {
                out.push(b[j].clone());
                j += 1;
            }
        }
        out.extend_from_slice(&a[i..]);
        out.extend_from_slice(&b[j..]);
        Ok(out)
    }
}
