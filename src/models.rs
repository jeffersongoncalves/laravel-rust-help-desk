//! The help desk tables.

use laravel::db::Json;
use laravel::model::model;
use laravel::time::Timestamp;
use serde_json::Value;

#[model(table = "help_desk_departments")]
pub struct Department {
    pub id: i64,
    pub name: String,
    pub slug: String,
    pub description: Option<String>,
    pub email: Option<String>,
    #[default]
    pub is_active: bool,
    #[default]
    pub sort_order: i32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model(table = "help_desk_department_operator")]
pub struct DepartmentOperator {
    pub id: i64,
    pub department_id: i64,
    pub operator_type: String,
    pub operator_id: String,
    pub role: String,
    #[default]
    pub email_notifications: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model(table = "help_desk_categories")]
pub struct Category {
    pub id: i64,
    pub department_id: i64,
    pub parent_id: Option<i64>,
    pub name: String,
    pub slug: String,
    pub description: Option<String>,
    #[default]
    pub is_active: bool,
    #[default]
    pub sort_order: i32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Business hours: `{"mon": ["09:00", "18:00"], ...}` in UTC; a missing day is closed.
pub type BusinessHours = std::collections::BTreeMap<String, [String; 2]>;

/// First-response and resolution targets. The most specific active policy wins:
/// department + priority, department only, priority only, then a generic one.
#[model(table = "help_desk_sla_policies")]
pub struct SlaPolicy {
    pub id: i64,
    pub department_id: Option<i64>,
    pub priority: Option<String>,
    pub first_response_minutes: i32,
    pub resolution_minutes: i32,
    pub business_hours: Option<Json<BusinessHours>>,
    #[default]
    pub is_active: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model(table = "help_desk_tickets")]
pub struct Ticket {
    pub id: i64,
    pub uuid: String,
    /// `HD-00042`, from the id once inserted.
    pub reference_number: String,
    pub department_id: i64,
    pub category_id: Option<i64>,
    pub user_type: String,
    pub user_id: String,
    pub assigned_to_type: Option<String>,
    pub assigned_to_id: Option<String>,
    pub title: String,
    pub description: String,
    /// A [`TicketStatus`](crate::TicketStatus) value; read it with `current_status()`.
    pub status: String,
    /// A [`TicketPriority`](crate::TicketPriority) value; read it with `current_priority()`.
    pub priority: String,
    pub source: String,
    pub app_key: Option<String>,
    pub company_id: Option<String>,
    pub sla_policy_id: Option<i64>,
    pub closed_at: Option<Timestamp>,
    pub due_at: Option<Timestamp>,
    pub last_replied_at: Option<Timestamp>,
    pub first_response_at: Option<Timestamp>,
    pub sla_first_response_due_at: Option<Timestamp>,
    pub sla_resolution_due_at: Option<Timestamp>,
    pub sla_paused_at: Option<Timestamp>,
    #[default]
    pub total_sla_paused_minutes: i32,
    pub sla_first_response_breached_at: Option<Timestamp>,
    pub sla_resolution_breached_at: Option<Timestamp>,
    /// `requester` / `company` / `app` snapshots, plus anything the app adds.
    pub metadata: Option<Json<Value>>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model(table = "help_desk_ticket_comments")]
pub struct TicketComment {
    pub id: i64,
    pub ticket_id: i64,
    pub author_type: Option<String>,
    pub author_id: Option<String>,
    pub body: String,
    /// A [`CommentType`](crate::CommentType) value.
    pub comment_type: String,
    pub is_internal: bool,
    pub metadata: Option<Json<Value>>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model(table = "help_desk_ticket_attachments")]
pub struct TicketAttachment {
    pub id: i64,
    pub uuid: String,
    pub ticket_id: i64,
    pub comment_id: Option<i64>,
    pub uploaded_by_type: String,
    pub uploaded_by_id: String,
    pub file_name: String,
    pub file_path: String,
    pub disk: String,
    pub mime_type: Option<String>,
    pub file_size: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model(table = "help_desk_ticket_history")]
pub struct TicketHistory {
    pub id: i64,
    pub ticket_id: i64,
    pub performer_type: Option<String>,
    pub performer_id: Option<String>,
    /// A [`HistoryAction`](crate::HistoryAction) value.
    pub action: String,
    pub field: Option<String>,
    pub old_value: Option<String>,
    pub new_value: Option<String>,
    pub description: Option<String>,
    pub metadata: Option<Json<Value>>,
    pub logged_at: Timestamp,
}

#[model(table = "help_desk_ticket_watchers")]
pub struct TicketWatcher {
    pub id: i64,
    pub ticket_id: i64,
    pub watcher_type: String,
    pub watcher_id: String,
    pub watched_at: Timestamp,
}
