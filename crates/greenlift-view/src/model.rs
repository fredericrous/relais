//! The tickets of one programme as a view draws them.

/// What a ticket is doing, as a view draws it.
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

/// Why a ticket is held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hold {
    pub class: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphTicket {
    pub id: String,
    pub name: String,
    pub state: NodeState,
    pub blocked_by: Vec<String>,
    /// `None` until the loader reads hold reasons.
    pub hold: Option<Hold>,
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

    /// Whether a live session works any ticket.
    pub fn has_worked(&self) -> bool {
        self.tickets
            .iter()
            .any(|ticket| matches!(self.state_of(ticket), NodeState::Worked { .. }))
    }
}
