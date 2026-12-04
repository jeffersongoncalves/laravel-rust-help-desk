//! SLA due dates, pauses, first response and breach checks.

use std::time::Duration;

use laravel::time::Timestamp;

use crate::models::{BusinessHours, SlaPolicy, Ticket};
use crate::{CommentType, TicketStatus, events};

const DAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

fn minutes_of(clock: &str) -> Option<i64> {
    let (hours, minutes) = clock.split_once(':')?;
    let minutes = minutes.get(..2).unwrap_or(minutes);
    Some(hours.parse::<i64>().ok()? * 60 + minutes.parse::<i64>().ok()?)
}

/// `start` plus `minutes`, counting only minutes inside `hours` (UTC weekly windows). `None`
/// hours = 24/7. Fails when no day is open.
///
/// # Errors
///
/// Fails when `hours` has no usable open window.
pub fn add_business_minutes(
    start: Timestamp,
    minutes: i64,
    hours: Option<&BusinessHours>,
) -> laravel::Result<Timestamp> {
    let Some(hours) = hours.filter(|h| !h.is_empty()) else {
        return Ok(start + Duration::from_secs(u64::try_from(minutes.max(0)).unwrap_or(0) * 60));
    };
    let mut cursor = start.as_second();
    let mut remaining = minutes.max(0) * 60;
    // A year of days either finishes or proves there's no open day.
    for _ in 0..366 {
        let day = cursor.div_euclid(86_400);
        let day_start = day * 86_400;
        // 1970-01-01 was a Thursday (4, counting Sunday as 0).
        let weekday = usize::try_from((day + 4).rem_euclid(7)).unwrap_or(0);
        let window = hours.get(DAYS[weekday]).and_then(|[open, close]| {
            Some((
                day_start + minutes_of(open)? * 60,
                day_start + minutes_of(close)? * 60,
            ))
        });
        if let Some((open, close)) = window {
            cursor = cursor.max(open);
            if cursor < close {
                let available = close - cursor;
                if remaining <= available {
                    return Ok(Timestamp::from_second(cursor + remaining)?);
                }
                remaining -= available;
            }
        }
        cursor = day_start + 86_400;
    }
    Err(laravel::abort_with(
        500,
        "SLA business_hours has no open day; cannot compute a due date.",
    ))
}

async fn resolve_policy(ticket: &Ticket) -> laravel::Result<Option<SlaPolicy>> {
    let candidates = [
        (Some(ticket.department_id), Some(ticket.priority.clone())),
        (Some(ticket.department_id), None),
        (None, Some(ticket.priority.clone())),
        (None, None),
    ];
    for (department, priority) in candidates {
        let found = SlaPolicy::query()
            .filter(
                SlaPolicy::is_active.eq(true)
                    & SlaPolicy::department_id.eq(department)
                    & SlaPolicy::priority.eq(priority),
            )
            .order_by(SlaPolicy::id.asc())
            .first()
            .await?;
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}

/// Stamp a new ticket with its SLA policy and both due dates (no-op without a matching policy).
pub(crate) async fn apply(ticket: &mut Ticket) -> laravel::Result<()> {
    let Some(policy) = resolve_policy(ticket).await? else {
        return Ok(());
    };
    let hours = policy.business_hours.as_ref().map(|h| &h.0);
    let first = add_business_minutes(
        ticket.created_at,
        i64::from(policy.first_response_minutes),
        hours,
    )?;
    let resolution = add_business_minutes(
        ticket.created_at,
        i64::from(policy.resolution_minutes),
        hours,
    )?;
    laravel::model::update!(ticket {
        sla_policy_id: Some(policy.id),
        sla_first_response_due_at: Some(first),
        sla_resolution_due_at: Some(resolution),
    })
    .await?;
    Ok(())
}

/// Pending/OnHold pause the resolution clock; leaving them pushes the due date by the pause.
pub(crate) async fn track_pause(
    ticket: &mut Ticket,
    from: TicketStatus,
    to: TicketStatus,
) -> laravel::Result<()> {
    if to.pauses_sla() && !from.pauses_sla() {
        laravel::model::update!(ticket {
            sla_paused_at: Some(Timestamp::now()),
        })
        .await?;
    } else if from.pauses_sla()
        && !to.pauses_sla()
        && let Some(paused_at) = ticket.sla_paused_at
    {
        let minutes = (Timestamp::now().as_second() - paused_at.as_second()).max(0) / 60;
        let total = ticket
            .total_sla_paused_minutes
            .saturating_add(i32::try_from(minutes).unwrap_or(i32::MAX));
        let due = match ticket.sla_resolution_due_at {
            Some(due) => Some(Timestamp::from_second(due.as_second() + minutes * 60)?),
            None => None,
        };
        laravel::model::update!(ticket {
            total_sla_paused_minutes: total,
            sla_resolution_due_at: due,
            sla_paused_at: None,
        })
        .await?;
    }
    Ok(())
}

/// The first public reply from someone other than the requester sets `first_response_at`.
pub(crate) async fn record_first_response(
    ticket: &mut Ticket,
    kind: CommentType,
    author: Option<(&str, &str)>,
) -> laravel::Result<()> {
    let by_requester = author == Some((ticket.user_type.as_str(), ticket.user_id.as_str()));
    if ticket.first_response_at.is_none() && kind == CommentType::Reply && !by_requester {
        laravel::model::update!(ticket {
            first_response_at: Some(Timestamp::now()),
        })
        .await?;
    }
    Ok(())
}

/// Breached tickets found by [`check_breaches`].
#[derive(Debug, Default)]
pub struct Breaches {
    pub first_response: Vec<Ticket>,
    pub resolution: Vec<Ticket>,
}

/// Flag open tickets past their first-response due date (never answered) or resolution due
/// date (not paused), once each, dispatching the breach events. `dry_run` only lists them.
///
/// # Errors
///
/// Fails when a query or a listener fails.
pub async fn check_breaches(dry_run: bool) -> laravel::Result<Breaches> {
    let now = Timestamp::now();
    let first_response = Ticket::active()
        .filter(
            Ticket::sla_first_response_due_at.is_not_null()
                & Ticket::sla_first_response_due_at.lt(now)
                & Ticket::first_response_at.is_null()
                & Ticket::sla_first_response_breached_at.is_null(),
        )
        .get()
        .await?;
    let resolution = Ticket::active()
        .filter(
            Ticket::sla_resolution_due_at.is_not_null()
                & Ticket::sla_resolution_due_at.lt(now)
                & Ticket::sla_paused_at.is_null()
                & Ticket::sla_resolution_breached_at.is_null(),
        )
        .get()
        .await?;
    if dry_run {
        return Ok(Breaches {
            first_response,
            resolution,
        });
    }
    let mut breaches = Breaches::default();
    for mut ticket in first_response {
        laravel::model::update!(ticket {
            sla_first_response_breached_at: Some(now),
        })
        .await?;
        events::emit(events::SlaFirstResponseBreached {
            ticket: ticket.clone(),
        })
        .await?;
        breaches.first_response.push(ticket);
    }
    for mut ticket in resolution {
        laravel::model::update!(ticket {
            sla_resolution_breached_at: Some(now),
        })
        .await?;
        events::emit(events::SlaResolutionBreached {
            ticket: ticket.clone(),
        })
        .await?;
        breaches.resolution.push(ticket);
    }
    Ok(breaches)
}
