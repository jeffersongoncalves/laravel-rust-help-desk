use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("help_desk_departments", |table| {
            table.id();
            table.string("name").unique();
            table.string("slug").unique();
            table.text("description").nullable();
            table.string("email").nullable();
            table.boolean("is_active").default(true);
            table.integer("sort_order").default(0);
            table.timestamps();
        })
        .await?;

    // Actors (requesters, operators, authors) are `kind` + `id` strings: any user model, any key type.
    tx.schema()
        .create("help_desk_department_operator", |table| {
            table.id();
            table
                .foreign_id("department_id")
                .references("help_desk_departments")
                .cascade_on_delete();
            table.string("operator_type");
            table.string("operator_id");
            table.string("role").length(32).default("operator");
            table.boolean("email_notifications").default(true);
            table.timestamps();
            table.unique(["department_id", "operator_type", "operator_id"]);
            table.index(["operator_type", "operator_id"]);
        })
        .await?;

    tx.schema()
        .create("help_desk_categories", |table| {
            table.id();
            table
                .foreign_id("department_id")
                .references("help_desk_departments")
                .cascade_on_delete();
            table.big_integer("parent_id").nullable();
            table.string("name");
            table.string("slug");
            table.text("description").nullable();
            table.boolean("is_active").default(true);
            table.integer("sort_order").default(0);
            table.timestamps();
            table.unique(["department_id", "slug"]);
        })
        .await?;

    tx.schema()
        .create("help_desk_sla_policies", |table| {
            table.id();
            table.big_integer("department_id").nullable();
            table.string("priority").length(16).nullable();
            table.integer("first_response_minutes");
            table.integer("resolution_minutes");
            table.json("business_hours").nullable();
            table.boolean("is_active").default(true);
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("help_desk_tickets", |table| {
            table.id();
            table.string("uuid").length(36).unique();
            table.string("reference_number").length(32).unique();
            table
                .foreign_id("department_id")
                .references("help_desk_departments");
            table.big_integer("category_id").nullable();
            table.string("user_type");
            table.string("user_id");
            table.string("assigned_to_type").nullable();
            table.string("assigned_to_id").nullable();
            table.string("title");
            table.long_text("description");
            table.string("status").length(32).default("open");
            table.string("priority").length(16).default("medium");
            table.string("source").length(32).default("web");
            table.string("app_key").length(64).nullable();
            table.string("company_id").length(64).nullable();
            table.big_integer("sla_policy_id").nullable();
            table.timestamp("closed_at").nullable();
            table.timestamp("due_at").nullable();
            table.timestamp("last_replied_at").nullable();
            table.timestamp("first_response_at").nullable();
            table.timestamp("sla_first_response_due_at").nullable();
            table.timestamp("sla_resolution_due_at").nullable();
            table.timestamp("sla_paused_at").nullable();
            table.integer("total_sla_paused_minutes").default(0);
            table.timestamp("sla_first_response_breached_at").nullable();
            table.timestamp("sla_resolution_breached_at").nullable();
            table.json("metadata").nullable();
            table.timestamps();
            table.index(["user_type", "user_id"]);
            table.index(["assigned_to_type", "assigned_to_id"]);
            table.index(["status", "priority"]);
            table.index(["department_id", "status"]);
            table.index(["app_key"]);
            table.index(["company_id"]);
        })
        .await?;

    tx.schema()
        .create("help_desk_ticket_comments", |table| {
            table.id();
            table
                .foreign_id("ticket_id")
                .references("help_desk_tickets")
                .cascade_on_delete();
            table.string("author_type").nullable();
            table.string("author_id").nullable();
            table.long_text("body");
            table.string("comment_type").length(16).default("reply");
            table.boolean("is_internal").default(false);
            table.json("metadata").nullable();
            table.timestamps();
            table.index(["author_type", "author_id"]);
        })
        .await?;

    tx.schema()
        .create("help_desk_ticket_attachments", |table| {
            table.id();
            table.string("uuid").length(36).unique();
            table
                .foreign_id("ticket_id")
                .references("help_desk_tickets")
                .cascade_on_delete();
            table.big_integer("comment_id").nullable();
            table.string("uploaded_by_type");
            table.string("uploaded_by_id");
            table.string("file_name");
            table.string("file_path").length(512);
            table.string("disk").length(32).default("local");
            table.string("mime_type").length(128).nullable();
            table.big_integer("file_size");
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("help_desk_ticket_history", |table| {
            table.id();
            table
                .foreign_id("ticket_id")
                .references("help_desk_tickets")
                .cascade_on_delete();
            table.string("performer_type").nullable();
            table.string("performer_id").nullable();
            table.string("action").length(64);
            table.string("field").length(64).nullable();
            table.text("old_value").nullable();
            table.text("new_value").nullable();
            table.text("description").nullable();
            table.json("metadata").nullable();
            table.timestamp("logged_at");
            table.index(["ticket_id", "logged_at"]);
        })
        .await?;

    tx.schema()
        .create("help_desk_ticket_watchers", |table| {
            table.id();
            table
                .foreign_id("ticket_id")
                .references("help_desk_tickets")
                .cascade_on_delete();
            table.string("watcher_type");
            table.string("watcher_id");
            table.timestamp("watched_at");
            table.unique(["ticket_id", "watcher_type", "watcher_id"]);
        })
        .await?;

    Ok(())
}
