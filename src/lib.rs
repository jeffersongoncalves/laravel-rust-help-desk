//! Help desk and ticketing for Laravel for Rust.
//!
//! Tickets with departments, categories, comments (replies, internal notes, system comments),
//! attachments, watchers, an audit history, status rules and SLA policies (business hours,
//! pauses, breach checks). Every change dispatches an event from [`events`].

mod enums;
pub mod events;
mod models;
mod sla;
mod tickets;

use laravel::config::{Config, Env};
use laravel::console::clap;
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;
use serde_json::{Map, Value, json};

pub use enums::{CommentType, HistoryAction, TicketPriority, TicketStatus};
pub use models::{
    BusinessHours, Category, Department, DepartmentOperator, SlaPolicy, Ticket, TicketAttachment,
    TicketComment, TicketHistory, TicketWatcher,
};
pub use sla::{Breaches, add_business_minutes, check_breaches};
pub use tickets::{NewTicket, close_stale};

/// Who acts: a user type label and its id (any key type), plus optional display fields copied
/// into metadata, so the ticket still names them after a rename or delete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    pub kind: String,
    pub id: String,
    pub name: Option<String>,
    pub email: Option<String>,
}

impl Actor {
    #[must_use]
    pub fn new(kind: impl Into<String>, id: impl ToString) -> Self {
        Self {
            kind: kind.into(),
            id: id.to_string(),
            name: None,
            email: None,
        }
    }

    #[must_use]
    pub fn named(mut self, name: impl Into<String>, email: Option<String>) -> Self {
        self.name = Some(name.into());
        self.email = email;
        self
    }

    /// `{"name": .., "email": ..}` with only the fields that are set.
    #[must_use]
    pub fn snapshot(&self) -> Value {
        let mut map = Map::new();
        if let Some(name) = &self.name {
            map.insert("name".into(), json!(name));
        }
        if let Some(email) = &self.email {
            map.insert("email".into(), json!(email));
        }
        Value::Object(map)
    }
}

/// Package config, read from `HELPDESK_*` env vars.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelpDeskConfig {
    /// Reference numbers are `<prefix>-00042`. Default `HD`.
    pub reference_prefix: String,
    pub default_status: TicketStatus,
    pub default_priority: TicketPriority,
    /// `HELPDESK_ALLOW_REOPEN`, default true: closed tickets may go back to open.
    pub allow_reopen: bool,
    /// `HELPDESK_AUTO_CLOSE_DAYS`: `help-desk:close-stale` closes resolved tickets idle this long.
    pub auto_close_days: Option<u64>,
    /// `HELPDESK_APP_KEY` / `HELPDESK_APP_NAME`: stamped on tickets when several apps share the
    /// tables.
    pub app_key: Option<String>,
    pub app_name: Option<String>,
    /// `HELPDESK_ATTACHMENT_DISK`, default `local`.
    pub attachment_disk: String,
    pub attachment_path: String,
    pub allowed_extensions: Vec<String>,
    pub max_file_size_kb: u64,
}

impl Default for HelpDeskConfig {
    fn default() -> Self {
        Self {
            reference_prefix: "HD".into(),
            default_status: TicketStatus::Open,
            default_priority: TicketPriority::Medium,
            allow_reopen: true,
            auto_close_days: None,
            app_key: None,
            app_name: None,
            attachment_disk: "local".into(),
            attachment_path: "help-desk/attachments".into(),
            allowed_extensions: [
                "jpg", "jpeg", "png", "gif", "pdf", "doc", "docx", "xls", "xlsx", "csv", "txt",
                "zip",
            ]
            .map(str::to_owned)
            .to_vec(),
            max_file_size_kb: 10_240,
        }
    }
}

pub(crate) fn settings() -> HelpDeskConfig {
    laravel::config::config()
        .section::<HelpDeskConfig>()
        .clone()
}

/// `help-desk:check-sla-breaches [--dry-run]`.
#[derive(clap::Parser)]
#[command(
    name = "help-desk:check-sla-breaches",
    about = "Flag open tickets whose SLA first-response or resolution due date has passed"
)]
pub struct CheckSlaBreachesCommand {
    /// Show what would be flagged without flagging.
    #[arg(long)]
    dry_run: bool,
}

#[laravel::console::command]
impl CheckSlaBreachesCommand {
    async fn handle(self) -> laravel::Result<()> {
        let breaches = check_breaches(self.dry_run).await?;
        let verb = if self.dry_run {
            "Would flag"
        } else {
            "Flagged"
        };
        for ticket in &breaches.first_response {
            println!(
                "  {verb} first-response breach: {}",
                ticket.reference_number
            );
        }
        for ticket in &breaches.resolution {
            println!("  {verb} resolution breach: {}", ticket.reference_number);
        }
        println!(
            "Checked SLA breaches: {} first-response, {} resolution.",
            breaches.first_response.len(),
            breaches.resolution.len()
        );
        Ok(())
    }
}

/// `help-desk:close-stale [--days N] [--status resolved] [--dry-run]`.
#[derive(clap::Parser)]
#[command(
    name = "help-desk:close-stale",
    about = "Close tickets idle for a number of days"
)]
pub struct CloseStaleCommand {
    /// Days of inactivity (default: HELPDESK_AUTO_CLOSE_DAYS).
    #[arg(long)]
    days: Option<u64>,
    /// Only tickets in this status.
    #[arg(long, default_value = "resolved")]
    status: String,
    /// Show what would be closed without closing.
    #[arg(long)]
    dry_run: bool,
}

#[laravel::console::command]
impl CloseStaleCommand {
    async fn handle(self) -> laravel::Result<()> {
        let Some(days) = self.days.or(settings().auto_close_days) else {
            println!("Auto-close is not configured. Set HELPDESK_AUTO_CLOSE_DAYS or use --days.");
            return Ok(());
        };
        let tickets = close_stale(days, self.status.parse()?, self.dry_run).await?;
        let verb = if self.dry_run {
            "Would close"
        } else {
            "Closed"
        };
        for ticket in &tickets {
            println!("  {verb}: {} - {}", ticket.reference_number, ticket.title);
        }
        println!("{verb} {} stale ticket(s).", tickets.len());
        Ok(())
    }
}

/// Reads `HELPDESK_*`, registers the migration and the two commands. Schedule them in the app.
pub struct HelpDeskServiceProvider;

impl ServiceProvider for HelpDeskServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        let defaults = HelpDeskConfig::default();
        config.set(HelpDeskConfig {
            allow_reopen: env
                .get("HELPDESK_ALLOW_REOPEN")
                .unwrap_or(defaults.allow_reopen),
            auto_close_days: env
                .get::<u64>("HELPDESK_AUTO_CLOSE_DAYS")
                .filter(|&d| d > 0),
            app_key: env
                .get::<String>("HELPDESK_APP_KEY")
                .filter(|k| !k.is_empty()),
            app_name: env
                .get::<String>("HELPDESK_APP_NAME")
                .filter(|n| !n.is_empty()),
            attachment_disk: env
                .get("HELPDESK_ATTACHMENT_DISK")
                .unwrap_or(defaults.attachment_disk.clone()),
            ..defaults
        });
    }

    fn register(&self, app: &mut Registrar) {
        app.migrations().add(migrations());
        app.commands().add::<CheckSlaBreachesCommand>();
        app.commands().add::<CloseStaleCommand>();
    }
}

laravel::db::migrations!(fn migrations = "database/migrations");
