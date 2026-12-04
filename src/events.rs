//! Events the help desk dispatches. Listen with `#[laravel::event::listener]`.

use crate::models::{Ticket, TicketAttachment, TicketComment};
use crate::{Actor, TicketPriority, TicketStatus};

pub(crate) async fn emit<E: Send + Sync + 'static>(event: E) -> laravel::Result<()> {
    laravel::event::dispatch(event).await
}

#[derive(Debug, Clone)]
pub struct TicketCreated {
    pub ticket: Ticket,
}

#[derive(Debug, Clone)]
pub struct TicketStatusChanged {
    pub ticket: Ticket,
    pub from: TicketStatus,
    pub to: TicketStatus,
    pub by: Option<Actor>,
}

#[derive(Debug, Clone)]
pub struct TicketPriorityChanged {
    pub ticket: Ticket,
    pub from: TicketPriority,
    pub to: TicketPriority,
    pub by: Option<Actor>,
}

#[derive(Debug, Clone)]
pub struct TicketAssigned {
    pub ticket: Ticket,
    pub operator: Actor,
    pub by: Option<Actor>,
}

#[derive(Debug, Clone)]
pub struct TicketUnassigned {
    pub ticket: Ticket,
    pub by: Option<Actor>,
}

#[derive(Debug, Clone)]
pub struct TicketClosed {
    pub ticket: Ticket,
    pub by: Option<Actor>,
}

#[derive(Debug, Clone)]
pub struct TicketReopened {
    pub ticket: Ticket,
    pub by: Option<Actor>,
}

#[derive(Debug, Clone)]
pub struct CommentAdded {
    pub ticket: Ticket,
    pub comment: TicketComment,
}

#[derive(Debug, Clone)]
pub struct AttachmentAdded {
    pub ticket: Ticket,
    pub attachment: TicketAttachment,
}

#[derive(Debug, Clone)]
pub struct AttachmentRemoved {
    pub ticket: Ticket,
    pub attachment: TicketAttachment,
    pub by: Option<Actor>,
}

#[derive(Debug, Clone)]
pub struct SlaFirstResponseBreached {
    pub ticket: Ticket,
}

#[derive(Debug, Clone)]
pub struct SlaResolutionBreached {
    pub ticket: Ticket,
}
