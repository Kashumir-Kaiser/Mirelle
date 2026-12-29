//! The broker serializes access to this state. A completed rename is never undone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ticket {
    pub job: u64,
    pub revision: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Running,
    Comparing,
    Ready,
    Committing,
    Cancelled,
    Complete,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Validated,
    Approve,
    BeginSave,
    Collision,
    Saved,
    Cancel,
    Fail,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gate {
    ticket: Ticket,
    compare: bool,
    phase: Phase,
}

impl Gate {
    pub fn new(ticket: Ticket, compare: bool) -> Self {
        Self {
            ticket,
            compare,
            phase: Phase::Running,
        }
    }

    pub fn phase(self) -> Phase {
        self.phase
    }
    pub fn ticket(self) -> Ticket {
        self.ticket
    }
    pub fn apply(&mut self, ticket: Ticket, event: Event) -> bool {
        if event == Event::BeginSave {
            if !crate::guards::permit_save(
                self.ticket.job,
                self.ticket.revision,
                ticket.job,
                ticket.revision,
                self.phase == Phase::Ready,
            ) {
                return false;
            }
            self.phase = Phase::Committing;
            return true;
        }
        if self.ticket != ticket {
            return false;
        }
        use Event::*;
        use Phase::*;
        self.phase = match (self.phase, event) {
            (Running, Validated) if self.compare => Comparing,
            (Running, Validated) | (Comparing, Approve) => Ready,
            (Committing, Collision) => Comparing,
            (Committing, Saved) => Complete,
            (Running | Ready | Comparing, Cancel) => Cancelled,
            (Running | Ready | Comparing | Committing, Fail) => Failed,
            _ => return false,
        };
        true
    }
}
