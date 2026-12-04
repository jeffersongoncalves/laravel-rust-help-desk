![Laravel Rust Help Desk](banners/laravel-rust-help-desk.png)

# Laravel Rust Help Desk

[![Release](https://img.shields.io/github/v/release/jeffersongoncalves/laravel-rust-help-desk?style=flat-square)](https://github.com/jeffersongoncalves/laravel-rust-help-desk/releases)
[![Tests](https://img.shields.io/github/actions/workflow/status/jeffersongoncalves/laravel-rust-help-desk/tests.yml?branch=main&label=tests&style=flat-square)](https://github.com/jeffersongoncalves/laravel-rust-help-desk/actions/workflows/tests.yml)
[![License](https://img.shields.io/github/license/jeffersongoncalves/laravel-rust-help-desk?style=flat-square)](LICENSE.md)

Help desk and ticketing for [Laravel for Rust](https://laravel.com/rust). It covers:

- **Tickets** with reference numbers (`HD-00042`), status rules, priorities, assignment and watchers.
- **Organization:** departments with operators, and categories.
- **Comments:** public replies, internal notes and system comments.
- **Attachments** on any storage disk, with an extension and size check.
- **Audit history** of every change.
- **SLA policies:** business hours, pauses while a ticket waits on the requester, first-response tracking and breach checks.

Every change dispatches an event, so notifications, webhooks and UIs live in your app.

Rust port of the core of [jeffersongoncalves/laravel-help-desk](https://github.com/jeffersongoncalves/laravel-help-desk).

> Laravel for Rust is in beta (0.x). This crate follows it and may break with it until 1.0.

## Installation

```toml
[dependencies]
laravel-rust-help-desk = { git = "https://github.com/jeffersongoncalves/laravel-rust-help-desk" }
```

```rust
use laravel_rust_help_desk::HelpDeskServiceProvider;

.with_providers(|providers| {
    providers.add(HelpDeskServiceProvider);
})
```

Run `migrate`. The tables are prefixed with `help_desk_`.

## Configuration

| Env | Default |
|---|---|
| `HELPDESK_ALLOW_REOPEN` | `true` (closed tickets may go back to open) |
| `HELPDESK_AUTO_CLOSE_DAYS` | off (`help-desk:close-stale` closes resolved tickets idle this long) |
| `HELPDESK_APP_KEY` / `HELPDESK_APP_NAME` | none (stamped on tickets when several apps share the tables) |
| `HELPDESK_ATTACHMENT_DISK` | `local` |

Set the rest of `HelpDeskConfig` in your app's `with_config`:

- reference prefix
- default status and priority
- attachment path
- allowed extensions
- maximum file size

## Usage

Requesters, operators and authors are `Actor`s: a user type label plus an id of any key type. The optional name and email are copied into metadata, so a ticket still names people after a rename or delete.

```rust
use laravel_rust_help_desk::{Actor, Department, NewTicket, Ticket, TicketPriority, TicketStatus};

let ada = Actor::new("User", user.id).named("Ada", Some("ada@acme.com".into()));
let bob = Actor::new("User", operator.id);

let support = Department::make("Support", None).await?;
support.add_operator(&bob, "operator").await?;

let mut new = NewTicket::new(support.id, "Can't log in", "The reset link expired");
new.priority = Some(TicketPriority::High);
let mut ticket = Ticket::open(&ada, new).await?;

ticket.assign(&bob, None).await?;
ticket.reply(&bob, "Sent you a new link").await?;  // first response, for the SLA
ticket.note(&bob, "Mailer was down").await?;      // internal note
ticket.attach(&ada, "screenshot.png", bytes, None).await?;
ticket.change_status(TicketStatus::Resolved, Some(&bob)).await?;
ticket.watch(&bob).await?;

let mine = Ticket::opened_by(&ada).get().await?;
let queue = Ticket::unassigned().get().await?;
let history = ticket.history().await?;
```

### Status rules

| From | To |
|---|---|
| open | pending, in_progress, on_hold, resolved, closed |
| pending | open, in_progress, on_hold, resolved, closed |
| in_progress | pending, on_hold, resolved, closed |
| on_hold | open, pending, in_progress, resolved, closed |
| resolved | open, closed |
| closed | open (when reopening is allowed) |

Any other move fails with `422`. Closing stamps `closed_at`, and reopening clears it.

### SLA

To attach SLA targets, add `SlaPolicy` rows. The most specific active policy wins, in this order:

1. department + priority
2. department only
3. priority only
4. generic

`business_hours` is a weekly map in UTC, such as `{"mon": ["09:00", "18:00"]}`. A day that's missing is closed; no map means the clock runs 24/7.

How the clock moves:

- **Pause:** `pending` and `on_hold` pause the resolution clock. Leaving them pushes the due date forward by the paused time.
- **First response:** the first public reply from anyone other than the requester sets `first_response_at`.

Two commands, to schedule in your app:

```rust
app.schedule().command("help-desk:check-sla-breaches").every_five_minutes();
app.schedule().command("help-desk:close-stale").daily();
```

- `help-desk:check-sla-breaches [--dry-run]` flags each breached ticket once. It dispatches `SlaFirstResponseBreached` or `SlaResolutionBreached`.
- `help-desk:close-stale [--days N] [--status resolved] [--dry-run]` closes tickets that have been idle for that long.

### Events

Listen with `#[laravel::event::listener]` to anything in `laravel_rust_help_desk::events`:

| Group | Events |
|---|---|
| Ticket lifecycle | `TicketCreated`, `TicketStatusChanged`, `TicketPriorityChanged`, `TicketClosed`, `TicketReopened` |
| Assignment | `TicketAssigned`, `TicketUnassigned` |
| Comments and files | `CommentAdded`, `AttachmentAdded`, `AttachmentRemoved` |
| SLA | `SlaFirstResponseBreached`, `SlaResolutionBreached` |

## Not in 0.1 yet

The PHP package has more than this core. These parts are planned for later releases:

- inbound email (IMAP, Mailgun, Postmark, Resend and SendGrid webhooks)
- email notifications
- automation rules
- canned responses
- knowledge base articles
- satisfaction feedback
- the signed remote API (client and server)

## Differences from the PHP package

- **Actors instead of morphs:** an `Actor` is a type label and id pair. Ids are stored as strings.
- **Renamed columns:** comment `type` is `comment_type`, history `created_at` is `logged_at` and watcher `created_at` is `watched_at`.
- **No soft deletes.** There is also no per-app query scope: filter on `app_key` yourself.
- **History is written by the operations themselves,** not by event listeners.

## Testing

```bash
cargo test
```

## License

The MIT License (MIT). See [LICENSE](LICENSE.md).
