use std::time::Duration;

use laravel::config::Env;
use laravel::db::Json;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_help_desk::events::{
    CommentAdded, SlaFirstResponseBreached, TicketClosed, TicketCreated, TicketReopened,
    TicketStatusChanged,
};
use laravel_rust_help_desk::{
    Actor, BusinessHours, Department, HelpDeskServiceProvider, HistoryAction, NewTicket, SlaPolicy,
    Ticket, TicketPriority, TicketStatus, add_business_minutes, check_breaches, close_stale,
};

fn app(db: &str) -> Application {
    Application::configure()
        .replace_env(Env::from_iter([
            ("APP_ENV", "testing"),
            (
                "APP_KEY",
                "base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
            ),
            ("DB_CONNECTION", "primary"),
            (
                "DATABASE_URL",
                &format!("sqlite://target/help-desk-{db}.sqlite?mode=rwc"),
            ),
            ("HELPDESK_APP_KEY", "shop"),
        ]))
        .with_providers(|providers| {
            providers.add(HelpDeskServiceProvider);
        })
        .refresh_database()
        .create()
}

fn ada() -> Actor {
    Actor::new("User", 1).named("Ada", Some("ada@acme.com".into()))
}

fn bob() -> Actor {
    Actor::new("Operator", 7).named("Bob", None)
}

async fn policy(department_id: Option<i64>, priority: Option<&str>, minutes: i32) -> SlaPolicy {
    create!(SlaPolicy {
        department_id,
        priority: priority.map(str::to_owned),
        first_response_minutes: minutes,
        resolution_minutes: minutes * 4,
        business_hours: None::<Json<BusinessHours>>,
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn a_ticket_goes_through_its_life() -> laravel::Result<()> {
    app("life")
        .scope(async || {
            let events = laravel::event::fake();
            let support = Department::make("Customer Support", None).await?;
            assert_eq!(support.slug, "customer-support");
            support.add_operator(&bob(), "operator").await?;
            support.add_operator(&bob(), "lead").await?;
            assert_eq!(support.operators().await?[0].role, "lead");
            assert!(support.has_operator(&bob()).await?);

            policy(None, None, 600).await;
            let specific = policy(Some(support.id), Some("high"), 60).await;

            let mut new = NewTicket::new(support.id, "Can't log in", "Reset link expired");
            new.priority = Some(TicketPriority::High);
            new.company_name = Some("Acme".into());
            let mut ticket = Ticket::open(&ada(), new).await?;
            assert_eq!(ticket.reference_number, format!("HD-{:05}", ticket.id));
            assert_eq!(ticket.current_status(), TicketStatus::Open);
            assert_eq!(ticket.app_key.as_deref(), Some("shop"));
            assert_eq!(
                ticket.sla_policy_id,
                Some(specific.id),
                "most specific policy"
            );
            let due = ticket.sla_first_response_due_at.unwrap();
            assert_eq!(due.as_second() - ticket.created_at.as_second(), 3600);
            let metadata = &ticket.metadata.as_ref().unwrap().0;
            assert_eq!(metadata["requester"]["name"], "Ada");
            assert_eq!(metadata["company"]["name"], "Acme");
            events.assert_dispatched::<TicketCreated>();

            // Requester replies and internal notes aren't a first response.
            ticket.reply(&ada(), "Any news?").await?;
            ticket.note(&bob(), "Checking the mailer").await?;
            assert!(ticket.first_response_at.is_none());
            ticket.reply(&bob(), "Sent a new link").await?;
            assert!(ticket.first_response_at.is_some());
            assert_eq!(ticket.comments(false).await?.len(), 2);
            assert_eq!(ticket.comments(true).await?.len(), 3);
            events.assert_dispatched_times::<CommentAdded>(3);

            // Pending pauses the resolution clock; resuming clears the pause.
            ticket
                .change_status(TicketStatus::Pending, Some(&bob()))
                .await?;
            assert!(ticket.sla_paused_at.is_some());
            ticket
                .change_status(TicketStatus::InProgress, Some(&bob()))
                .await?;
            assert!(ticket.sla_paused_at.is_none());

            ticket.assign(&bob(), None).await?;
            assert_eq!(ticket.assignee(), Some(Actor::new("Operator", 7)));
            assert_eq!(Ticket::assigned_to(&bob()).count().await?, 1);
            ticket.unassign(None).await?;
            assert_eq!(Ticket::unassigned().count().await?, 1);

            ticket.close(Some(&bob())).await?;
            assert!(ticket.closed_at.is_some());
            let refused = ticket.change_status(TicketStatus::Pending, None).await;
            assert!(refused.is_err(), "closed only goes back to open");
            ticket.reopen(Some(&ada())).await?;
            assert!(ticket.closed_at.is_none());
            events
                .assert_dispatched::<TicketClosed>()
                .assert_dispatched::<TicketReopened>()
                .assert_dispatched_where::<TicketStatusChanged>(|e| {
                    e.from == TicketStatus::Pending && e.to == TicketStatus::InProgress
                });

            ticket.change_priority(TicketPriority::Urgent, None).await?;
            let actions: Vec<String> = ticket
                .history()
                .await?
                .into_iter()
                .map(|h| h.action)
                .collect();
            for action in [
                HistoryAction::Created,
                HistoryAction::CommentAdded,
                HistoryAction::StatusChanged,
                HistoryAction::Assigned,
                HistoryAction::Unassigned,
                HistoryAction::Closed,
                HistoryAction::Reopened,
                HistoryAction::PriorityChanged,
            ] {
                assert!(
                    actions.iter().any(|a| a == action.as_str()),
                    "{action} logged"
                );
            }

            ticket.watch(&bob()).await?;
            ticket.watch(&bob()).await?;
            assert_eq!(ticket.watchers().await?, vec![Actor::new("Operator", 7)]);
            ticket.unwatch(&bob()).await?;
            assert!(ticket.watchers().await?.is_empty());

            assert_eq!(Ticket::opened_by(&ada()).count().await?, 1);
            assert!(
                Ticket::find_by_reference(&ticket.reference_number)
                    .await?
                    .is_some()
            );
            assert!(Ticket::find_by_uuid(&ticket.uuid).await?.is_some());
            Ok(())
        })
        .await
}

#[tokio::test]
async fn attachments_are_checked_stored_and_removed() -> laravel::Result<()> {
    app("attachments")
        .scope(async || {
            let disk = laravel::storage::fake("local")?;
            let support = Department::make("Support", None).await?;
            let ticket =
                Ticket::open(&ada(), NewTicket::new(support.id, "Invoice", "Wrong total")).await?;

            let attachment = ticket
                .attach(&ada(), "..\\..\\Invoice.PDF", "%PDF", None)
                .await?;
            assert_eq!(attachment.file_name, "Invoice.PDF");
            assert_eq!(attachment.file_size, 4);
            assert!(
                attachment
                    .file_path
                    .starts_with(&format!("help-desk/attachments/{}/", ticket.uuid))
            );
            disk.assert_exists(&attachment.file_path).await;
            assert_eq!(attachment.contents().await?, b"%PDF");

            assert!(
                ticket
                    .attach(&ada(), "virus.exe", "MZ", None)
                    .await
                    .is_err()
            );
            assert_eq!(ticket.attachments().await?.len(), 1);

            let path = attachment.file_path.clone();
            attachment.remove(Some(&bob())).await?;
            disk.assert_missing(&path).await;
            assert!(ticket.attachments().await?.is_empty());
            Ok(())
        })
        .await
}

#[tokio::test]
async fn breaches_are_flagged_once_and_stale_tickets_close() -> laravel::Result<()> {
    app("breaches")
        .scope(async || {
            let events = laravel::event::fake();
            let support = Department::make("Support", None).await?;
            policy(None, None, 30).await;
            let mut ticket =
                Ticket::open(&ada(), NewTicket::new(support.id, "Down", "Site is down")).await?;
            let past = Timestamp::now() - Duration::from_secs(60);
            update!(ticket {
                sla_first_response_due_at: Some(past),
            })
            .await?;

            assert_eq!(check_breaches(true).await?.first_response.len(), 1);
            assert_eq!(check_breaches(false).await?.first_response.len(), 1);
            assert!(
                check_breaches(false).await?.first_response.is_empty(),
                "flagged once"
            );
            events.assert_dispatched_times::<SlaFirstResponseBreached>(1);

            ticket.change_status(TicketStatus::Resolved, None).await?;
            tokio::time::sleep(Duration::from_millis(1100)).await;
            assert_eq!(close_stale(0, TicketStatus::Resolved, true).await?.len(), 1);
            let closed = close_stale(0, TicketStatus::Resolved, false).await?;
            assert_eq!(closed[0].current_status(), TicketStatus::Closed);
            Ok(())
        })
        .await
}

#[test]
fn business_minutes_skip_closed_hours() -> laravel::Result<()> {
    let hours: BusinessHours = ["mon", "tue", "wed", "thu", "fri"]
        .into_iter()
        .map(|day| (day.to_owned(), ["09:00".to_owned(), "18:00".to_owned()]))
        .collect();
    // 2024-01-05 is a Friday: one hour left that day, the second one Monday from 09:00.
    let friday: Timestamp = "2024-01-05T17:00:00Z".parse()?;
    let due = add_business_minutes(friday, 120, Some(&hours))?;
    assert_eq!(due, "2024-01-08T10:00:00Z".parse::<Timestamp>()?);

    let early: Timestamp = "2024-01-08T06:00:00Z".parse()?;
    assert_eq!(
        add_business_minutes(early, 30, Some(&hours))?,
        "2024-01-08T09:30:00Z".parse::<Timestamp>()?
    );
    assert_eq!(
        add_business_minutes(friday, 120, None)?,
        "2024-01-05T19:00:00Z".parse::<Timestamp>()?
    );
    let never: BusinessHours = [(
        "someday".to_owned(),
        ["09:00".to_owned(), "18:00".to_owned()],
    )]
    .into_iter()
    .collect();
    assert!(add_business_minutes(friday, 10, Some(&never)).is_err());
    Ok(())
}
