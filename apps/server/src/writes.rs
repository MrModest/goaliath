use std::collections::{BTreeMap, HashSet};

use axum::http::StatusCode;
use chrono::{NaiveDate, NaiveTime, SecondsFormat, Utc};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};
use sqlx::{QueryBuilder, Sqlite, SqliteConnection, SqlitePool};

use crate::{
    db::{
        BacklogMember, Error, Kind, Result, TICKETS, TicketRef, backlog_members, entity, exists,
        find_key, key_sql, new_id, realm_id, recheck, resolve,
    },
    logic::{Calendar, DayTick, Schedule, today},
};

const ACTIVE_STATUSES: &[&str] = &[
    "backlog",
    "todo",
    "in_progress",
    "paused",
    "blocked",
    "done",
    "cancelled",
];
const GOAL_STATUSES: &[&str] = &[
    "backlog",
    "formalized",
    "in_progress",
    "paused",
    "blocked",
    "done",
    "cancelled",
];
const ROUTINE_STATUSES: &[&str] = &["backlog", "building", "paused", "accomplished", "failed"];
const STEP_STATUSES: &[&str] = &["todo", "wip", "done", "skip"];
const ENVIRONMENT_COLORS: &[&str] = &[
    "orange", "blue", "teal", "violet", "slate", "amber", "rose", "green",
];
const ICON_PATTERN: &str = "^[A-Z][A-Za-z0-9]{1,40}$";
pub const TICK_VALUES: &[&str] = &["success", "fail", "skip"];
/// Kinds that can be a parent of some ticket.
pub const PARENTS: &[Kind] = &[Kind::Goal, Kind::Task];

/// The kinds a ticket of `kind` may have as its parent: a goal's parent is a goal, and a task's
/// or routine's is a goal or a task.
pub fn parents(kind: Kind) -> &'static [Kind] {
    if kind == Kind::Goal {
        &[Kind::Goal]
    } else {
        PARENTS
    }
}
/// Columns stored in `routine_schedules` rather than `tickets`.
const SCHEDULE: &[&str] = &["weekdays", "every_n_weeks", "anchor_date", "time"];

#[derive(Clone, Copy)]
enum Input {
    Text,
    Icon,
    Choice(&'static [&'static str]),
    Flag,
    Integer,
    Positive,
    Date,
    Time,
    /// A goal's or task's key; stored as `parent_id`.
    Parent,
    /// A task's key; stored as the step's `ticket_id`.
    TaskKey,
    /// A backlog list's UUID.
    BacklogList,
    /// A realm's prefix; stored as `realm_id`.
    Realm,
    Weekdays,
    EnvironmentIds,
    /// `labels` or `spaces`: the field name is also the table.
    Tags,
}

impl Input {
    fn expected(self) -> &'static str {
        match self {
            Self::Text | Self::Icon | Self::Choice(_) | Self::Date | Self::Time => "a string",
            Self::Flag => "a boolean",
            Self::Integer => "an integer",
            Self::Positive => "a positive integer",
            Self::Parent => "a key such as LIFE-2",
            Self::TaskKey => "a key such as LIFE-3",
            Self::BacklogList => "a UUID",
            Self::Realm => "a realm prefix such as LIFE",
            Self::Weekdays => "an array of integers from 1 to 7",
            Self::EnvironmentIds => "an array of UUIDs",
            Self::Tags => "an array of strings",
        }
    }
}

struct Field {
    name: &'static str,
    input: Input,
    required: bool,
    nullable: bool,
}

fn fields(kind: Kind, creating: bool) -> Vec<Field> {
    use Input::*;
    let field = |name, input| Field {
        name,
        input,
        required: false,
        nullable: false,
    };
    let required = |name, input| Field {
        name,
        input,
        required: creating,
        nullable: false,
    };
    let nullable = |name, input| Field {
        name,
        input,
        required: false,
        nullable: true,
    };
    let mut fields = match kind {
        Kind::Goal => vec![field("status", Choice(GOAL_STATUSES))],
        Kind::Task => vec![
            field("status", Choice(ACTIVE_STATUSES)),
            nullable("backlog_list_id", BacklogList),
        ],
        Kind::Step => {
            let mut fields = vec![
                required("text", Text),
                field("status", Choice(STEP_STATUSES)),
                nullable("due", Date),
                field("environment_ids", EnvironmentIds),
                field("pinned", Flag),
            ];
            if !creating {
                fields.push(field("task_key", TaskKey));
            }
            fields
        }
        Kind::Routine => vec![
            field("status", Choice(ROUTINE_STATUSES)),
            field("weekdays", Weekdays),
            field("every_n_weeks", Positive),
            field("anchor_date", Date),
            nullable("time", Time),
        ],
        Kind::Environment => vec![
            required("name", Text),
            nullable("icon", Icon),
            nullable("color", Choice(ENVIRONMENT_COLORS)),
        ],
        Kind::BacklogList => {
            let mut fields = vec![required("name", Text)];
            if creating {
                fields.push(required("realm", Realm));
            } else {
                fields.push(field("position", Integer));
            }
            fields
        }
        Kind::Comment => vec![Field {
            name: "body",
            input: Text,
            required: true,
            nullable: false,
        }],
    };
    if kind.is_ticket() {
        fields.extend([
            // Focus groups routines by parent, so a routine keeps one.
            if kind == Kind::Routine {
                required("parent", Parent)
            } else {
                nullable("parent", Parent)
            },
            required("name", Text),
            // Required for a ticket without a parent; checked in insert.
            field("realm", Realm),
            field("description", Text),
            field("pinned", Flag),
            nullable("deadline", Date),
            field("labels", Tags),
            field("spaces", Tags),
        ]);
    }
    fields
}

pub fn object_schema(properties: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": properties, "required": required, "additionalProperties": false })
}

pub fn entity_schema(kind: Kind, creating: bool) -> Value {
    use Input::*;
    let mut properties = Map::new();
    let mut required = Vec::new();
    for field in fields(kind, creating) {
        let mut schema = match field.input {
            Text | Parent | TaskKey | BacklogList | Realm => json!({ "type": "string" }),
            Icon => json!({ "type": "string", "pattern": ICON_PATTERN }),
            Choice(options) => json!({ "type": "string", "enum": options }),
            Flag => json!({ "type": "boolean" }),
            Integer => json!({ "type": "integer" }),
            Positive => json!({ "type": "integer", "minimum": 1 }),
            Date => json!({ "type": "string", "format": "date" }),
            Time => json!({ "type": "string", "pattern": "^([01][0-9]|2[0-3]):[0-5][0-9]$" }),
            EnvironmentIds => json!({ "type": "array", "items": { "type": "string" } }),
            Tags => json!({ "type": "array", "items": { "type": "string" } }),
            Weekdays => {
                json!({ "type": "array", "items": { "type": "integer", "minimum": 1, "maximum": 7 } })
            }
        };
        if let Some(description) = match field.name {
            "parent" if field.nullable && kind == Kind::Goal => {
                Some("The parent goal's key, such as LIFE-1, or null to remove the parent.")
            }
            "parent" if field.nullable => Some(
                "The parent goal's or task's key, such as LIFE-2, or null to remove the parent. The parent must be in the same realm.",
            ),
            "parent" => Some("The parent goal's or task's key, such as LIFE-2."),
            "realm" if kind == Kind::BacklogList => Some("The realm's prefix, such as LIFE."),
            "realm" if creating => Some(
                "The realm's prefix, such as LIFE. Required for a ticket without a parent; a child always takes its parent's realm, so leave it out or pass the same one.",
            ),
            "realm" => Some(
                "Move this top-level ticket and its whole tree to the realm with this prefix. Every ticket in the tree gets a new key from that realm, and a comment recording the old key; the old keys stop working. A ticket with a parent can't move on its own: move its root.",
            ),
            "due" | "deadline" | "anchor_date" => Some("Date in YYYY-MM-DD format."),
            "environment_ids" => {
                Some("Replaces the whole set of environment ids. Send [] to clear it.")
            }
            "backlog_list_id" => {
                Some("Append to this backlog list (its id). Use null for the general backlog.")
            }
            "task_key" => Some("Move the step to the end of this task (its key, such as LIFE-3)."),
            "labels" => Some(
                "Replaces the whole set of labels. Whitespace inside a label becomes '-'; labels match case-insensitively and reuse the existing casing. Send [] to clear it.",
            ),
            "spaces" => Some(
                "Replaces the ticket's own spaces (scopes such as homelab or household), normalized like labels. Children inherit them: a ticket's effective spaces are its own plus every ancestor's, and a child can add spaces but not remove inherited ones. Send [] to clear it.",
            ),
            _ => None,
        } {
            schema["description"] = json!(description);
        }
        properties.insert(
            field.name.into(),
            if field.nullable {
                json!({ "anyOf": [schema, { "type": "null" }] })
            } else {
                schema
            },
        );
        if field.required {
            required.push(field.name);
        }
    }
    object_schema(json!(properties), &required)
}

pub fn date(field: &str, value: &str) -> Result<NaiveDate> {
    let invalid = || Error::expected(field, "a date in YYYY-MM-DD format");
    let date = NaiveDate::parse_from_str(value, "%Y-%m-%d").map_err(|_| invalid())?;
    if value.len() != 10 || date.to_string() != value {
        return Err(invalid());
    }
    Ok(date)
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

pub fn argument<T: DeserializeOwned>(args: &Value, key: &str, expected: &str) -> Result<T> {
    decode_argument(&args[key], key, expected)
}

fn decode_argument<T: DeserializeOwned>(value: &Value, field: &str, expected: &str) -> Result<T> {
    if value.is_null() {
        return Err(Error::required(field));
    }
    serde_json::from_value(value.clone()).map_err(|_| Error::expected(field, expected))
}

/// Rejects a parent that is `ticket` itself or one of its descendants.
async fn check_cycle(conn: &mut SqliteConnection, parent: &str, ticket: &str) -> Result<()> {
    let cycle: bool = sqlx::query_scalar(
        "WITH RECURSIVE ancestors(id) AS (
             SELECT ? UNION
             SELECT t.parent_id FROM ancestors a JOIN tickets t ON t.id = a.id
             WHERE t.parent_id IS NOT NULL
         ) SELECT EXISTS (SELECT 1 FROM ancestors WHERE id = ?)",
    )
    .bind(parent)
    .bind(ticket)
    .fetch_one(conn)
    .await?;
    if cycle {
        return Err(Error::invalid("A ticket cannot be its own ancestor"));
    }
    Ok(())
}

type Columns = Vec<(&'static str, Value)>;

/// Separate from the row's own columns: replaced after the row is written.
#[derive(Default)]
struct Relations {
    environment_ids: Option<Vec<String>>,
    tags: Vec<(&'static str, Vec<String>)>,
}

const MAX_LABEL_LEN: usize = 50;

/// Trims each label or space name, joins inner whitespace with '-', and drops case-insensitive
/// duplicates (the first spelling wins). `field` is `labels` or `spaces`. Shared by REST and MCP.
pub fn normalize_labels(field: &str, labels: Vec<String>) -> Result<Vec<String>> {
    let mut result: Vec<String> = Vec::new();
    for label in labels {
        let label = label.split_whitespace().collect::<Vec<_>>().join("-");
        if label.is_empty() {
            return Err(Error::invalid(format!("{field} must not be empty")));
        }
        if label.chars().count() > MAX_LABEL_LEN {
            return Err(Error::invalid(format!(
                "{field} must be at most {MAX_LABEL_LEN} characters"
            )));
        }
        if !result
            .iter()
            .any(|seen| seen.to_lowercase() == label.to_lowercase())
        {
            result.push(label);
        }
    }
    Ok(result)
}

/// The link column of `labels` or `spaces`.
fn tag_id(table: &str) -> &'static str {
    if table == "spaces" {
        "space_id"
    } else {
        "label_id"
    }
}

/// Replaces a ticket's `labels` or `spaces` (`table`) with `names`.
pub async fn replace_labels(
    conn: &mut SqliteConnection,
    ticket: &str,
    table: &str,
    names: Vec<String>,
) -> Result<()> {
    let tag_id = tag_id(table);
    sqlx::query(&format!("DELETE FROM ticket_{table} WHERE ticket_id = ?"))
        .bind(ticket)
        .execute(&mut *conn)
        .await?;
    for name in names {
        sqlx::query(&format!(
            "INSERT INTO {table} (id, name) VALUES (?, ?) ON CONFLICT (name) DO NOTHING"
        ))
        .bind(new_id())
        .bind(&name)
        .execute(&mut *conn)
        .await?;
        sqlx::query(&format!(
            "INSERT INTO ticket_{table} ({tag_id}, ticket_id) SELECT id, ? FROM {table} WHERE name = ?"
        ))
        .bind(ticket)
        .bind(&name)
        .execute(&mut *conn)
        .await?;
    }
    drop_unused_labels(conn).await
}

/// Deletes labels and spaces that no ticket uses.
async fn drop_unused_labels(conn: &mut SqliteConnection) -> Result<()> {
    for table in ["labels", "spaces"] {
        let tag_id = tag_id(table);
        sqlx::query(&format!(
            "DELETE FROM {table} WHERE NOT EXISTS (SELECT 1 FROM ticket_{table} WHERE {tag_id} = {table}.id)"
        ))
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

async fn write_relations(
    conn: &mut SqliteConnection,
    id: &str,
    relations: Relations,
) -> Result<()> {
    if let Some(ids) = relations.environment_ids {
        replace_step_environments(conn, id, ids).await?;
    }
    for (table, names) in relations.tags {
        replace_labels(conn, id, table, names).await?;
    }
    Ok(())
}

async fn columns(
    conn: &mut SqliteConnection,
    kind: Kind,
    id: Option<&str>,
    data: Value,
    timestamp: &str,
) -> Result<(Columns, Relations)> {
    let Value::Object(mut input) = data else {
        return Err(Error::expected("body", "an object"));
    };
    let fields = fields(kind, id.is_none());
    if let Some(name) = input
        .keys()
        .find(|name| !fields.iter().any(|field| field.name == *name))
    {
        return Err(Error::invalid(format!("Unknown field {name}")));
    }
    let mut columns = Vec::new();
    let mut relations = Relations::default();
    for field in fields {
        let name = field.name;
        let Some(mut value) = input.remove(name) else {
            if field.required {
                return Err(Error::required(name));
            }
            continue;
        };
        let invalid = || Error::expected(name, field.input.expected());
        if matches!(field.input, Input::Realm) && !field.required && value.is_null() {
            // No realm: a child takes its parent's, and insert asks for one otherwise.
            continue;
        }
        if field.required && value.is_null() {
            return Err(Error::required(name));
        }
        if !(field.nullable && value.is_null()) {
            match field.input {
                Input::Text => {
                    let text = value.as_str().ok_or_else(invalid)?;
                    if matches!(name, "name" | "text" | "body") {
                        let text = text.trim();
                        if text.is_empty() {
                            return Err(Error::invalid(format!("{name} must not be empty")));
                        }
                        value = json!(text);
                    }
                }
                Input::Icon => {
                    let icon = value.as_str().ok_or_else(invalid)?;
                    let bytes = icon.as_bytes();
                    if !(2..=41).contains(&bytes.len())
                        || !bytes[0].is_ascii_uppercase()
                        || !bytes[1..].iter().all(u8::is_ascii_alphanumeric)
                    {
                        return Err(Error::invalid(format!("icon must match {ICON_PATTERN}")));
                    }
                }
                Input::Choice(options) => {
                    let value = value.as_str().ok_or_else(invalid)?;
                    if !options.contains(&value) {
                        return Err(Error::choice(
                            name,
                            value,
                            &format!(" for {}", kind.name()),
                            options,
                        ));
                    }
                }
                Input::Flag if value.is_boolean() => {}
                Input::Integer if value.is_i64() => {}
                Input::Positive if value.as_i64().is_some_and(|n| n >= 1) => {}
                Input::Date => {
                    date(name, value.as_str().ok_or_else(invalid)?)?;
                }
                Input::Time => {
                    let s = value.as_str().ok_or_else(invalid)?;
                    let invalid = || Error::expected(name, "a time in HH:MM format");
                    let time = NaiveTime::parse_from_str(s, "%H:%M").map_err(|_| invalid())?;
                    if time.format("%H:%M").to_string() != s {
                        return Err(invalid());
                    }
                }
                Input::Parent => {
                    let key = value.as_str().ok_or_else(invalid)?;
                    let parent = resolve(conn, key, "parent", parents(kind)).await?;
                    if let Some(id) = id {
                        check_cycle(conn, &parent.id, id).await?;
                    }
                    columns.push(("parent_id", json!(parent.id)));
                    continue;
                }
                Input::TaskKey => {
                    let key = value.as_str().ok_or_else(invalid)?;
                    let task = resolve(conn, key, "task_key", &[Kind::Task]).await?;
                    columns.push(("ticket_id", json!(task.id)));
                    continue;
                }
                Input::BacklogList => {
                    exists(conn, Kind::BacklogList, value.as_str().ok_or_else(invalid)?).await?;
                }
                Input::Realm => {
                    let realm = realm_id(conn, value.as_str().ok_or_else(invalid)?).await?;
                    columns.push(("realm_id", json!(realm)));
                    continue;
                }
                Input::EnvironmentIds => {
                    relations.environment_ids =
                        Some(serde_json::from_value(value).map_err(|_| invalid())?);
                    continue;
                }
                Input::Tags => {
                    let names = serde_json::from_value(value).map_err(|_| invalid())?;
                    relations.tags.push((name, normalize_labels(name, names)?));
                    continue;
                }
                Input::Weekdays => {
                    let days: Vec<u8> = serde_json::from_value(value).map_err(|_| invalid())?;
                    let mut mask = 0;
                    for day in days {
                        if !(1..=7).contains(&day) {
                            return Err(invalid());
                        }
                        mask |= 1 << (day - 1);
                    }
                    value = json!(mask);
                }
                _ => return Err(invalid()),
            }
        }
        if name == "parent" {
            columns.push(("parent_id", Value::Null));
            continue;
        }
        if name == "pinned" && id.is_none() && value == true {
            columns.push(("pinned_at", json!(timestamp)));
        }
        columns.push((name, value));
    }
    Ok((columns, relations))
}

/// Removes and returns the columns named in `names`.
fn take(columns: &mut Columns, names: &[&str]) -> Columns {
    let (taken, kept) = std::mem::take(columns)
        .into_iter()
        .partition(|(name, _)| names.contains(name));
    *columns = kept;
    taken
}

fn column<'a>(columns: &'a Columns, name: &str) -> Option<&'a Value> {
    columns.iter().find(|(n, _)| *n == name).map(|(_, v)| v)
}

async fn replace_step_environments(
    conn: &mut SqliteConnection,
    step_id: &str,
    environment_ids: Vec<String>,
) -> Result<()> {
    let ids = json!(environment_ids).to_string();
    let unknown: Option<String> = sqlx::query_scalar(
        "SELECT requested.value FROM json_each(?) AS requested
         WHERE NOT EXISTS (SELECT 1 FROM environments WHERE id = requested.value)
         LIMIT 1",
    )
    .bind(&ids)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(id) = unknown {
        return Err(Kind::Environment.missing(&id));
    }
    sqlx::query("DELETE FROM step_environments WHERE step_id = ?")
        .bind(step_id)
        .execute(&mut *conn)
        .await?;
    sqlx::query(
        "INSERT INTO step_environments (step_id, environment_id)
         SELECT DISTINCT ?, value FROM json_each(?)",
    )
    .bind(step_id)
    .bind(ids)
    .execute(conn)
    .await?;
    Ok(())
}

// Column names come from fields() and fixed internal names. All values are bound.
fn bind(query: &mut QueryBuilder<'_, Sqlite>, value: Value) {
    match value {
        Value::Null => {
            query.push_bind(Option::<i64>::None);
        }
        Value::Bool(flag) => {
            query.push_bind(flag);
        }
        Value::Number(number) => {
            query.push_bind(number.as_i64().unwrap());
        }
        Value::String(text) => {
            query.push_bind(text);
        }
        _ => unreachable!("only scalar values are stored"),
    }
}

async fn insert_row(conn: &mut SqliteConnection, table: &str, columns: Columns) -> Result<()> {
    let names = columns
        .iter()
        .map(|(name, _)| *name)
        .collect::<Vec<_>>()
        .join(", ");
    let mut query = QueryBuilder::new(format!("INSERT INTO {table} ({names}) VALUES ("));
    for (i, (_, value)) in columns.into_iter().enumerate() {
        if i > 0 {
            query.push(", ");
        }
        bind(&mut query, value);
    }
    query.push(")");
    query.build().execute(conn).await?;
    Ok(())
}

/// Sets `columns` on the row of `table` whose `key` column is `id`. `pinned` also sets or
/// clears `pinned_at`.
async fn update_row(
    conn: &mut SqliteConnection,
    table: &str,
    key: &str,
    id: &str,
    columns: Columns,
    timestamp: &str,
) -> Result<()> {
    if columns.is_empty() {
        return Ok(());
    }
    let mut query = QueryBuilder::new(format!("UPDATE {table} SET "));
    for (i, (name, value)) in columns.into_iter().enumerate() {
        if i > 0 {
            query.push(", ");
        }
        if name == "pinned" {
            if value == true {
                query
                    .push("pinned_at = coalesce(pinned_at, ")
                    .push_bind(timestamp.to_owned())
                    .push("), ");
            } else {
                query.push("pinned_at = NULL, ");
            }
        }
        query.push(name).push(" = ");
        bind(&mut query, value);
    }
    query
        .push(format!(" WHERE {key} = "))
        .push_bind(id.to_owned());
    query.build().execute(conn).await?;
    Ok(())
}

async fn next_step_position(conn: &mut SqliteConnection, task_id: &str) -> Result<i64> {
    Ok(
        sqlx::query_scalar("SELECT coalesce(max(position), -1) + 1 FROM steps WHERE ticket_id = ?")
            .bind(task_id)
            .fetch_one(conn)
            .await?,
    )
}

async fn next_child_position(conn: &mut SqliteConnection, parent: &str) -> Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT coalesce(max(position), -1) + 1 FROM tickets WHERE parent_id = ?",
    )
    .bind(parent)
    .fetch_one(conn)
    .await?)
}

/// Renumbers `list` (None: the general backlog) and returns the position after its last member.
async fn append_backlog(conn: &mut SqliteConnection, list_id: Option<&str>) -> Result<usize> {
    let members = backlog_members(conn)
        .await?
        .into_iter()
        .filter(|item| item.list_id.as_deref() == list_id)
        .collect::<Vec<_>>();
    set_backlog_positions(conn, &members).await?;
    Ok(members.len())
}

fn pins_task(kind: Kind, columns: &Columns) -> bool {
    kind == Kind::Task && column(columns, "pinned") == Some(&json!(true))
}

/// Pinning a task puts it on the Board, so a backlog task becomes todo (REST and MCP alike).
async fn start_pinned_task(conn: &mut SqliteConnection, id: &str) -> Result<()> {
    sqlx::query(
        "UPDATE tickets SET status = 'todo' WHERE id = ? AND type = 'task' AND status = 'backlog'",
    )
    .bind(id)
    .execute(conn)
    .await?;
    Ok(())
}

/// A ticket's realm UUID and key.
async fn ticket_realm(conn: &mut SqliteConnection, id: &str) -> Result<(String, String)> {
    Ok(sqlx::query_as(&format!(
        "SELECT t.realm_id, {} FROM tickets t WHERE t.id = ?",
        key_sql("t")
    ))
    .bind(id)
    .fetch_one(conn)
    .await?)
}

async fn realm_name(conn: &mut SqliteConnection, realm: &str) -> Result<String> {
    Ok(sqlx::query_scalar("SELECT name FROM realms WHERE id = ?")
        .bind(realm)
        .fetch_one(conn)
        .await?)
}

/// Refuses a parent outside the realm `realm` of the ticket `key` (None: a new ticket).
async fn check_parent_realm(
    conn: &mut SqliteConnection,
    parent: &str,
    realm: &str,
    key: Option<&str>,
) -> Result<()> {
    let (parent_realm, parent_key) = ticket_realm(conn, parent).await?;
    if parent_realm == realm {
        return Ok(());
    }
    let (theirs, ours) = (
        realm_name(conn, &parent_realm).await?,
        realm_name(conn, realm).await?,
    );
    let ticket = key.unwrap_or("The new ticket");
    Err(Error(
        StatusCode::CONFLICT,
        format!(
            "{parent_key} is in {theirs}, but {ticket} is in {ours}: a parent and its child must be in the same realm"
        ),
    ))
}

/// Refuses a list of another realm than the task's.
async fn check_list_realm(conn: &mut SqliteConnection, list: &str, realm: &str) -> Result<()> {
    let list_realm: String = sqlx::query_scalar("SELECT realm_id FROM backlog_lists WHERE id = ?")
        .bind(list)
        .fetch_one(&mut *conn)
        .await?;
    if list_realm != realm {
        return Err(Error(
            StatusCode::CONFLICT,
            format!(
                "That backlog list is in {}; a task can only go into a list of its own realm",
                realm_name(conn, &list_realm).await?
            ),
        ));
    }
    Ok(())
}

/// Moves the top-level ticket `root` and its whole tree to the realm `realm`. Parents first, each
/// ticket takes the next number of the new realm and gets a comment with its old key. Tasks leave
/// their named backlog lists, which belong to the old realm, for the end of the general Backlog.
async fn move_tree(
    conn: &mut SqliteConnection,
    root: &str,
    realm: &str,
    timestamp: &str,
) -> Result<()> {
    let tree: Vec<(String, String, Kind)> = sqlx::query_as(&format!(
        "WITH RECURSIVE tree(id, depth) AS (
             SELECT ?, 0 UNION ALL
             SELECT t.id, tree.depth + 1 FROM tickets t JOIN tree ON t.parent_id = tree.id
         )
         SELECT t.id, {}, t.type FROM tree JOIN tickets t ON t.id = tree.id
         ORDER BY tree.depth, t.position, t.number",
        key_sql("t")
    ))
    .bind(root)
    .fetch_all(&mut *conn)
    .await?;
    let tasks: Vec<String> = (tree.iter())
        .filter(|(_, _, kind)| *kind == Kind::Task)
        .map(|(id, _, _)| id.clone())
        .collect();
    for (id, old_key, _) in tree {
        sqlx::query("UPDATE key_sequences SET last_number = last_number + 1 WHERE realm = ?")
            .bind(realm)
            .execute(&mut *conn)
            .await?;
        sqlx::query(
            "UPDATE tickets SET realm_id = ?1, updated_at = ?2,
                 number = (SELECT last_number FROM key_sequences WHERE realm = ?1)
             WHERE id = ?3",
        )
        .bind(realm)
        .bind(timestamp)
        .bind(&id)
        .execute(&mut *conn)
        .await?;
        let (_, new_key) = ticket_realm(conn, &id).await?;
        sqlx::query(
            "INSERT INTO ticket_comments (id, ticket_id, body, created_at, updated_at) VALUES (?, ?, ?, ?, ?)",
        )
        .bind(new_id())
        .bind(&id)
        .bind(format!("Migrated: {old_key} -> {new_key}"))
        .bind(timestamp)
        .bind(timestamp)
        .execute(&mut *conn)
        .await?;
    }
    // Moved tasks leave any named list (it belongs to the old realm) and go to the end of the
    // general Backlog, after every row there, in tree order.
    let general = backlog_members(conn)
        .await?
        .into_iter()
        .filter(|item| item.list_id.is_none() && !tasks.contains(&item.id))
        .collect::<Vec<_>>();
    set_backlog_positions(conn, &general).await?;
    for (offset, id) in tasks.iter().enumerate() {
        sqlx::query(
            "INSERT INTO backlog_entries (ticket_id, list_id, position) VALUES (?, NULL, ?)
             ON CONFLICT (ticket_id) DO UPDATE SET list_id = NULL, position = excluded.position",
        )
        .bind(id)
        .bind((general.len() + offset) as i64)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

pub async fn create(pool: &SqlitePool, kind: Kind, data: Value) -> Result<Value> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let (_, item) = insert(&mut tx, kind, data, None).await?;
    tx.commit().await?;
    Ok(item)
}

/// Inserts a row and returns its new UUID and its entity. A step needs its task as `owner`, a
/// comment its ticket.
pub async fn insert(
    conn: &mut SqliteConnection,
    kind: Kind,
    data: Value,
    owner: Option<&TicketRef>,
) -> Result<(String, Value)> {
    let timestamp = now();
    let (mut columns, relations) = columns(conn, kind, None, data, &timestamp).await?;
    let pins = pins_task(kind, &columns);
    let id = new_id();
    let mut schedule = take(&mut columns, SCHEDULE);
    let list = take(&mut columns, &["backlog_list_id"]).pop();
    match kind {
        Kind::Step => {
            let task = owner.expect("a new step needs a task");
            exists(conn, Kind::Task, &task.id).await?;
            let position = next_step_position(conn, &task.id).await?;
            columns.extend([("ticket_id", json!(task.id)), ("position", json!(position))]);
        }
        Kind::Comment => {
            let owner = owner.expect("a new comment needs a ticket");
            exists(conn, owner.kind, &owner.id).await?;
            columns.push(("ticket_id", json!(owner.id)));
        }
        Kind::BacklogList => {
            let position: i64 =
                sqlx::query_scalar("SELECT coalesce(max(position), -1) + 1 FROM backlog_lists")
                    .fetch_one(&mut *conn)
                    .await?;
            columns.push(("position", json!(position)));
        }
        _ => {}
    }
    let mut backlog = None;
    if kind.is_ticket() {
        columns.push(("type", json!(kind)));
        if column(&columns, "status").is_none() {
            let status = if kind == Kind::Routine {
                "building"
            } else {
                "backlog"
            };
            columns.push(("status", json!(status)));
        }
        let realm = take(&mut columns, &["realm_id"])
            .pop()
            .map(|(_, realm)| realm);
        let realm = match column(&columns, "parent_id").cloned() {
            Some(Value::String(parent)) => {
                columns.push(("position", json!(next_child_position(conn, &parent).await?)));
                let (parent_realm, parent_key) = ticket_realm(conn, &parent).await?;
                if let Some(Value::String(realm)) = &realm {
                    check_parent_realm(conn, &parent, realm, None).await.map_err(|_| {
                        Error::invalid(format!(
                            "realm must be {parent_key}'s realm: a child always takes its parent's realm"
                        ))
                    })?;
                }
                parent_realm
            }
            _ => match realm {
                Some(Value::String(realm)) => realm,
                _ => {
                    return Err(Error::invalid(
                        "realm is required for a ticket without a parent",
                    ));
                }
            },
        };
        columns.push(("realm_id", json!(realm)));
        if kind == Kind::Task {
            let list = list.and_then(|(_, list)| list.as_str().map(str::to_owned));
            if let Some(list) = &list {
                check_list_realm(conn, list, &realm).await?;
            }
            let position = append_backlog(conn, list.as_deref()).await?;
            backlog = Some((list, position));
        }
    }
    columns.insert(0, ("id", json!(id)));
    insert_row(conn, kind.table(), columns).await?;
    if kind == Kind::Routine {
        if column(&schedule, "anchor_date").is_none() {
            schedule.push(("anchor_date", json!(today())));
        }
        schedule.insert(0, ("ticket_id", json!(id)));
        insert_row(conn, "routine_schedules", schedule).await?;
    }
    if let Some((list, position)) = backlog {
        sqlx::query("INSERT INTO backlog_entries (ticket_id, list_id, position) VALUES (?, ?, ?)")
            .bind(&id)
            .bind(list)
            .bind(position as i64)
            .execute(&mut *conn)
            .await?;
    }
    if pins {
        start_pinned_task(conn, &id).await?;
    }
    write_relations(conn, &id, relations).await?;
    let entity = entity(conn, kind, &id).await?;
    Ok((id, entity))
}

pub async fn update(pool: &SqlitePool, kind: Kind, id: &str, data: Value) -> Result<Value> {
    update_ticket(pool, &TicketRef::new(kind, id), data).await
}

/// `update` for a row found by key: the key is re-checked inside the transaction.
pub async fn update_ticket(pool: &SqlitePool, target: &TicketRef, data: Value) -> Result<Value> {
    let (kind, id) = (target.kind, target.id.as_str());
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    recheck(&mut tx, target).await?;
    exists(&mut tx, kind, id).await?;
    let timestamp = now();
    let (mut columns, relations) = columns(&mut tx, kind, Some(id), data, &timestamp).await?;
    let pins = pins_task(kind, &columns);
    if let Some(Value::String(task)) = column(&columns, "ticket_id").cloned() {
        let current: String = sqlx::query_scalar("SELECT ticket_id FROM steps WHERE id = ?")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
        if current != task {
            columns.push(("position", json!(next_step_position(&mut tx, &task).await?)));
        }
    }
    let mut move_to = None;
    if kind.is_ticket() {
        let (realm, key) = ticket_realm(&mut tx, id).await?;
        let current: Option<String> =
            sqlx::query_scalar("SELECT parent_id FROM tickets WHERE id = ?")
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
        let parent = column(&columns, "parent_id").cloned();
        if let Some((_, Value::String(new_realm))) = take(&mut columns, &["realm_id"]).pop()
            && new_realm != realm
        {
            if parent.is_some() {
                return Err(Error::invalid(
                    "Change the realm and the parent in separate requests",
                ));
            }
            if current.is_some() {
                return Err(Error::invalid(format!(
                    "{key} belongs to its parent's realm; move the top-level ticket to move the whole tree"
                )));
            }
            move_to = Some(new_realm);
        }
        if let Some(Value::String(parent)) = &parent {
            check_parent_realm(&mut tx, parent, &realm, Some(&key)).await?;
        }
    }
    if kind.is_ticket()
        && let Some(Value::String(parent)) = column(&columns, "parent_id").cloned()
    {
        let current: Option<String> =
            sqlx::query_scalar("SELECT parent_id FROM tickets WHERE id = ?")
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
        if current.as_deref() != Some(&parent) {
            columns.push((
                "position",
                json!(next_child_position(&mut tx, &parent).await?),
            ));
        }
    }
    if let Some(realm) = &move_to {
        move_tree(&mut tx, id, realm, &timestamp).await?;
    }
    if let Some((_, list)) = take(&mut columns, &["backlog_list_id"]).pop() {
        let list = list.as_str().map(str::to_owned);
        if let Some(list) = &list {
            let (realm, _) = ticket_realm(&mut tx, id).await?;
            check_list_realm(&mut tx, list, &realm).await?;
        }
        let current: Option<String> =
            sqlx::query_scalar("SELECT list_id FROM backlog_entries WHERE ticket_id = ?")
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?
                .flatten();
        if current != list {
            let position = append_backlog(&mut tx, list.as_deref()).await?;
            sqlx::query(
                "INSERT INTO backlog_entries (ticket_id, list_id, position) VALUES (?, ?, ?)
                 ON CONFLICT (ticket_id) DO UPDATE SET list_id = excluded.list_id, position = excluded.position",
            )
            .bind(id)
            .bind(list)
            .bind(position as i64)
            .execute(&mut *tx)
            .await?;
        }
    }
    let schedule = take(&mut columns, SCHEDULE);
    update_row(
        &mut tx,
        "routine_schedules",
        "ticket_id",
        id,
        schedule,
        &timestamp,
    )
    .await?;
    if !matches!(kind, Kind::Environment | Kind::BacklogList) {
        columns.push(("updated_at", json!(timestamp)));
    }
    update_row(&mut tx, kind.table(), "id", id, columns, &timestamp).await?;
    if pins {
        start_pinned_task(&mut tx, id).await?;
    }
    write_relations(&mut tx, id, relations).await?;
    let item = entity(&mut tx, kind, id).await?;
    tx.commit().await?;
    Ok(item)
}

pub async fn add_step(pool: &SqlitePool, task: &TicketRef, data: Value) -> Result<Value> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    recheck(&mut tx, task).await?;
    let (_, item) = insert(&mut tx, Kind::Step, data, Some(task)).await?;
    tx.commit().await?;
    Ok(item)
}

pub async fn add_steps(
    pool: &SqlitePool,
    task: &TicketRef,
    steps: Vec<Value>,
) -> Result<Vec<Value>> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    recheck(&mut tx, task).await?;
    exists(&mut tx, Kind::Task, &task.id).await?;
    let mut items = Vec::with_capacity(steps.len());
    for step in steps {
        items.push(insert(&mut tx, Kind::Step, step, Some(task)).await?.1);
    }
    tx.commit().await?;
    Ok(items)
}

pub async fn add_comment(pool: &SqlitePool, ticket: &TicketRef, data: Value) -> Result<Value> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    recheck(&mut tx, ticket).await?;
    let (_, item) = insert(&mut tx, Kind::Comment, data, Some(ticket)).await?;
    tx.commit().await?;
    Ok(item)
}

/// Deletes a row. Everything a ticket owns goes with it (foreign key cascades), but a ticket
/// with children is refused with 409, whatever its type.
pub async fn delete(pool: &SqlitePool, kind: Kind, id: &str) -> Result<()> {
    delete_ticket(pool, &TicketRef::new(kind, id)).await
}

/// `delete` for a row found by key: the key is re-checked inside the transaction.
pub async fn delete_ticket(pool: &SqlitePool, target: &TicketRef) -> Result<()> {
    let (kind, id) = (target.kind, target.id.as_str());
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    recheck(&mut tx, target).await?;
    if kind.is_ticket() {
        exists(&mut tx, kind, id).await?;
        let counts: std::collections::HashMap<Kind, i64> =
            sqlx::query_as("SELECT type, count(*) FROM tickets WHERE parent_id = ? GROUP BY type")
                .bind(id)
                .fetch_all(&mut *tx)
                .await?
                .into_iter()
                .collect();
        let children = TICKETS
            .iter()
            .filter_map(|child| {
                let count = *counts.get(child)?;
                let noun = child.name();
                Some(if count == 1 {
                    format!("1 {noun}")
                } else {
                    format!("{count} {noun}s")
                })
            })
            .collect::<Vec<_>>();
        if !children.is_empty() {
            let key: String = sqlx::query_scalar(&format!(
                "SELECT {} FROM tickets t WHERE id = ?",
                key_sql("t")
            ))
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
            return Err(Error(
                StatusCode::CONFLICT,
                format!(
                    "{key} has {}; move or delete them first",
                    children.join(", ")
                ),
            ));
        }
    }
    if kind == Kind::BacklogList {
        exists(&mut tx, kind, id).await?;
        // Reserve the first positions for the existing general list; NULLs sort after them.
        let general = backlog_members(&mut tx)
            .await?
            .into_iter()
            .filter(|item| item.list_id.is_none())
            .collect::<Vec<_>>();
        set_backlog_positions(&mut tx, &general).await?;
        sqlx::query("UPDATE backlog_entries SET list_id = NULL, position = NULL WHERE list_id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    let sql = format!("DELETE FROM {} WHERE id = ?", kind.table());
    if sqlx::query(&sql)
        .bind(id)
        .execute(&mut *tx)
        .await?
        .rows_affected()
        == 0
    {
        return Err(kind.missing(id));
    }
    drop_unused_labels(&mut tx).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn reorder_steps(pool: &SqlitePool, task: &TicketRef, data: Value) -> Result<()> {
    let ids: Vec<String> = argument(&data, "step_ids", "an array of UUIDs")?;
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    recheck(&mut tx, task).await?;
    exists(&mut tx, Kind::Task, &task.id).await?;
    let existing: Vec<String> =
        sqlx::query_scalar("SELECT id FROM steps WHERE ticket_id = ? ORDER BY id")
            .bind(&task.id)
            .fetch_all(&mut *tx)
            .await?;
    let mut given = ids.clone();
    given.sort_unstable();
    if given != existing {
        return Err(Error::invalid(
            "step_ids must contain every step of the task exactly once",
        ));
    }
    for (position, id) in ids.into_iter().enumerate() {
        sqlx::query("UPDATE steps SET position = ? WHERE id = ?")
            .bind(position as i64)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Reorders direct children of the submitted kinds within their existing slots.
pub async fn reorder_children(pool: &SqlitePool, parent: &TicketRef, data: &Value) -> Result<()> {
    let keys: Vec<String> = argument(data, "keys", "an array of keys")?;
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    recheck(&mut tx, parent).await?;
    let mut given = Vec::with_capacity(keys.len());
    let mut kinds = HashSet::new();
    for key in &keys {
        let child = find_key(&mut tx, key).await?;
        kinds.insert(child.kind);
        given.push(child.id);
    }
    let existing: Vec<(String, Kind)> = sqlx::query_as(
        "SELECT id, type FROM tickets WHERE parent_id = ? ORDER BY position, CASE type WHEN 'goal' THEN 0 WHEN 'task' THEN 1 ELSE 2 END, id",
    )
    .bind(&parent.id)
    .fetch_all(&mut *tx)
    .await?;
    let slots = existing
        .iter()
        .filter(|(_, kind)| kinds.contains(kind))
        .map(|(id, _)| id)
        .collect::<HashSet<_>>();
    let submitted = given.iter().collect::<HashSet<_>>();
    if submitted.len() != given.len() || submitted != slots {
        return Err(Error::invalid(format!(
            "keys must contain every child of the {} for the submitted kinds exactly once",
            parent.kind.name()
        )));
    }
    let mut given = given.into_iter();
    for (position, (id, kind)) in existing.into_iter().enumerate() {
        let id = if kinds.contains(&kind) {
            given.next().unwrap()
        } else {
            id
        };
        sqlx::query("UPDATE tickets SET position = ? WHERE id = ?")
            .bind(position as i64)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Stores each member's list and its position in `members`.
async fn set_backlog_positions(
    conn: &mut SqliteConnection,
    members: &[BacklogMember],
) -> Result<()> {
    for (position, member) in members.iter().enumerate() {
        sqlx::query(
            "INSERT INTO backlog_entries (ticket_id, list_id, position) VALUES (?, ?, ?)
             ON CONFLICT (ticket_id) DO UPDATE SET list_id = excluded.list_id, position = excluded.position",
        )
        .bind(&member.id)
        .bind(&member.list_id)
        .bind(position as i64)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Moves a backlog task to `index` among the rows `list_id` shows: its rows in the realm
/// `realm` (a prefix) when the page is filtered to one, or in every realm.
pub async fn move_backlog(pool: &SqlitePool, data: Value) -> Result<()> {
    let key: String = argument(&data, "key", "a key such as LIFE-3")?;
    let index: i64 = argument(&data, "index", "an integer")?;
    let list_id = match data.get("list_id") {
        None => return Err(Error::required("list_id")),
        Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_str()
                .ok_or_else(|| Error::expected("list_id", "a UUID or null"))?
                .to_owned(),
        ),
    };
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let view = match data.get("realm") {
        None | Some(Value::Null) => None,
        Some(Value::String(prefix)) => Some(realm_id(&mut tx, prefix).await?),
        Some(_) => return Err(Error::expected("realm", "a realm prefix or null")),
    };
    let ticket = find_key(&mut tx, &key).await?;
    if let Some(id) = &list_id {
        exists(&mut tx, Kind::BacklogList, id).await?;
        let (realm, _) = ticket_realm(&mut tx, &ticket.id).await?;
        check_list_realm(&mut tx, id, &realm).await?;
    }
    let shown =
        |item: &BacklogMember| !item.nested && view.as_ref().is_none_or(|r| *r == item.realm_id);
    let mut members = backlog_members(&mut tx).await?;
    let source = members
        .iter()
        .position(|item| item.id == ticket.id)
        .ok_or_else(|| Error::invalid("Only tasks in backlog status belong to the backlog"))?;
    let mut moved = members.remove(source);
    if moved.list_id == list_id && shown(&moved) {
        members.insert(source, moved);
        let mut target = members
            .into_iter()
            .filter(|item| item.list_id == list_id)
            .collect::<Vec<_>>();
        let slots = target
            .iter()
            .enumerate()
            .filter_map(|(i, item)| shown(item).then_some(i))
            .collect::<Vec<_>>();
        let from = slots
            .iter()
            .position(|&i| target[i].id == ticket.id)
            .unwrap();
        let to = index.clamp(0, slots.len() as i64 - 1) as usize;
        let mut at = from;
        while at != to {
            let next = if at < to { at + 1 } else { at - 1 };
            target.swap(slots[at], slots[next]);
            at = next;
        }
        set_backlog_positions(&mut tx, &target).await?;
        tx.commit().await?;
        return Ok(());
    }

    let mut target = members
        .into_iter()
        .filter(|item| item.list_id == list_id)
        .collect::<Vec<_>>();
    // `index` counts the rows the Backlog shows, which leave out nested tasks.
    let shown = (target.iter().enumerate())
        .filter(|(_, item)| shown(item))
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    let index = index.clamp(0, shown.len() as i64) as usize;
    let at = match (shown.get(index), shown.last()) {
        (Some(&at), _) => at,
        (None, Some(&last)) => last + 1,
        (None, None) => target.len(),
    };
    moved.list_id = list_id;
    target.insert(at, moved);
    set_backlog_positions(&mut tx, &target).await?;
    tx.commit().await?;
    Ok(())
}

#[derive(Serialize)]
pub struct TickResult {
    pub tick: DayTick,
    pub streak: usize,
}

/// Records `value` for the routine `key` names on `day` (default today); `skip` deletes the tick.
pub async fn tick(
    pool: &SqlitePool,
    key: &str,
    day: Option<NaiveDate>,
    value: &str,
) -> Result<TickResult> {
    if !TICK_VALUES.contains(&value) {
        return Err(Error::choice("tick value", value, "", TICK_VALUES));
    }
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let today = today();
    let day = day.unwrap_or(today);
    if day > today {
        return Err(Error::invalid("Cannot tick a future date"));
    }
    let routine = resolve(&mut tx, key, "a tick", &[Kind::Routine]).await?;
    let schedule: Schedule = sqlx::query_as(
        "SELECT weekdays, every_n_weeks, anchor_date FROM routine_schedules WHERE ticket_id = ?",
    )
    .bind(&routine.id)
    .fetch_one(&mut *tx)
    .await?;
    if value == "skip" {
        sqlx::query("DELETE FROM routine_ticks WHERE ticket_id = ? AND date = ?")
            .bind(&routine.id)
            .bind(day)
            .execute(&mut *tx)
            .await?;
    } else {
        sqlx::query(
            "INSERT INTO routine_ticks (id, ticket_id, date, value, ticked_at) VALUES (?, ?, ?, ?, ?)
             ON CONFLICT (ticket_id, date) DO UPDATE SET value = excluded.value, ticked_at = excluded.ticked_at",
        )
        .bind(new_id())
        .bind(&routine.id)
        .bind(day)
        .bind(value)
        .bind(now())
        .execute(&mut *tx)
        .await?;
    }
    let ticks: BTreeMap<_, _> = sqlx::query_as::<_, DayTick>(
        "SELECT date, value, ticked_at FROM routine_ticks WHERE ticket_id = ?",
    )
    .bind(&routine.id)
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .map(|tick| (tick.date, tick))
    .collect();
    let calendar = Calendar {
        schedule,
        today,
        ticks: Some(&ticks),
    };
    let result = TickResult {
        tick: calendar.day(day),
        streak: calendar.streak(),
    };
    tx.commit().await?;
    Ok(result)
}

/// Test bodies: a ticket without a parent goes into Life, the realm every new database has.
#[cfg(test)]
pub fn in_life(mut data: Value) -> Value {
    if data.get("parent").is_none_or(Value::is_null) && data.get("realm").is_none() {
        data["realm"] = json!("LIFE");
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `super::create` with the ticket in Life unless it has a parent.
    async fn create(pool: &SqlitePool, kind: Kind, data: Value) -> Result<Value> {
        super::create(
            pool,
            kind,
            if kind.is_ticket() {
                in_life(data)
            } else {
                data
            },
        )
        .await
    }
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    use uuid::Uuid;

    async fn pool() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                SqliteConnectOptions::new()
                    .in_memory(true)
                    .foreign_keys(true),
            )
            .await
            .unwrap();
        crate::db::migrate(&pool).await.unwrap();
        pool
    }

    /// Creates a ticket and returns its reference.
    async fn ticket(pool: &SqlitePool, kind: Kind, data: Value) -> TicketRef {
        let key = create(pool, kind, data).await.unwrap()["key"].clone();
        find_key(&mut pool.acquire().await.unwrap(), key.as_str().unwrap())
            .await
            .unwrap()
    }

    async fn count(pool: &SqlitePool, table: &str) -> i64 {
        sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
            .fetch_one(pool)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn environment_appearance_is_validated_and_nullable() {
        let pool = pool().await;
        let kind = Kind::Environment;
        let created = create(
            &pool,
            kind,
            json!({
                "name": "Test", "icon": "Invented42", "color": "amber"
            }),
        )
        .await
        .unwrap();
        let id = created["id"].as_str().unwrap().to_owned();
        assert_eq!(Uuid::parse_str(&id).unwrap().get_version_num(), 7);
        assert_eq!(
            created,
            json!({
                "id": id, "name": "Test", "icon": "Invented42", "color": "amber"
            })
        );

        for (field, value) in [
            ("icon", json!("house")),
            ("icon", json!("A")),
            ("icon", json!("A".repeat(42))),
            ("icon", json!("House-Icon")),
            ("icon", json!("House ")),
            ("icon", json!(42)),
            ("color", json!("#112233")),
            ("color", json!("Blue")),
        ] {
            let error = create(&pool, kind, json!({ "name": "Bad", (field): value }))
                .await
                .unwrap_err();
            assert_eq!(error.0, StatusCode::BAD_REQUEST);
            assert!(error.1.contains(field));
            let error = update(&pool, kind, &id, json!({ (field): value }))
                .await
                .unwrap_err();
            assert_eq!(error.0, StatusCode::BAD_REQUEST);
            assert!(error.1.contains(field));
        }

        let renamed = update(&pool, kind, &id, json!({ "name": "Renamed" }))
            .await
            .unwrap();
        assert_eq!(renamed["icon"], "Invented42");
        assert_eq!(renamed["color"], "amber");
        let cleared = update(&pool, kind, &id, json!({ "icon": null, "color": null }))
            .await
            .unwrap();
        assert_eq!(
            cleared,
            json!({ "id": id, "name": "Renamed", "icon": null, "color": null })
        );
    }

    #[tokio::test]
    async fn pinning_a_backlog_task_makes_it_todo_and_only_backlog_tickets_are_listed() {
        let pool = pool().await;
        let status = |item: &Value| item["status"].as_str().unwrap().to_owned();
        let task = create(&pool, Kind::Task, json!({ "name": "Task" }))
            .await
            .unwrap();
        assert_eq!(status(&task), "backlog");
        let id = ticket(&pool, Kind::Task, json!({ "name": "Other" }))
            .await
            .id;
        sqlx::query("DELETE FROM tickets WHERE name = 'Task'")
            .execute(&pool)
            .await
            .unwrap();
        let backlog = async || {
            let mut conn = pool.acquire().await.unwrap();
            backlog_members(&mut conn).await.unwrap().len()
        };
        assert_eq!(backlog().await, 1);

        let pinned = update(&pool, Kind::Task, &id, json!({ "pinned": true }))
            .await
            .unwrap();
        assert_eq!(status(&pinned), "todo");
        assert_eq!(backlog().await, 0, "todo tasks leave the backlog");
        // Unpinning keeps the status; pinning a task past backlog keeps its status too.
        let unpinned = update(&pool, Kind::Task, &id, json!({ "pinned": false }))
            .await
            .unwrap();
        assert_eq!(status(&unpinned), "todo");
        update(&pool, Kind::Task, &id, json!({ "status": "in_progress" }))
            .await
            .unwrap();
        let repinned = update(&pool, Kind::Task, &id, json!({ "pinned": true }))
            .await
            .unwrap();
        assert_eq!(status(&repinned), "in_progress");

        let created_pinned = create(
            &pool,
            Kind::Task,
            json!({ "name": "On board", "pinned": true }),
        )
        .await
        .unwrap();
        assert_eq!(status(&created_pinned), "todo");
        let goal = create(&pool, Kind::Goal, json!({ "name": "Goal", "pinned": true }))
            .await
            .unwrap();
        assert_eq!(status(&goal), "backlog", "the Board pin rule is for tasks");
        assert_eq!(backlog().await, 0);
    }

    #[tokio::test]
    async fn delete_refuses_any_ticket_with_children_and_cascades_what_it_owns() {
        let pool = pool().await;
        let goal = ticket(&pool, Kind::Goal, json!({ "name": "Goal" })).await; // LIFE-1
        let parent = ticket(
            &pool,
            Kind::Task,
            json!({ "name": "P", "parent": "LIFE-1" }),
        )
        .await; // LIFE-2
        let a = ticket(
            &pool,
            Kind::Task,
            json!({ "name": "A", "parent": "LIFE-1" }),
        )
        .await; // LIFE-3
        let b = ticket(
            &pool,
            Kind::Task,
            json!({ "name": "B", "parent": "LIFE-1" }),
        )
        .await; // LIFE-4
        let routine = ticket(
            &pool,
            Kind::Routine,
            json!({ "name": "R", "parent": "LIFE-2" }),
        )
        .await; // LIFE-5
        let child = ticket(
            &pool,
            Kind::Task,
            json!({ "name": "Child", "parent": "LIFE-3" }),
        )
        .await; // LIFE-6
        for (ticket, message) in [
            (&goal, "LIFE-1 has 3 tasks; move or delete them first"),
            (&parent, "LIFE-2 has 1 routine; move or delete them first"),
            (&a, "LIFE-3 has 1 task; move or delete them first"),
        ] {
            let error = delete(&pool, ticket.kind, &ticket.id).await.unwrap_err();
            assert_eq!(error.0, StatusCode::CONFLICT);
            assert_eq!(error.1, message);
        }

        // Owned rows cascade.
        let step = add_step(&pool, &b, json!({ "text": "S", "environment_ids": [] }))
            .await
            .unwrap();
        assert_eq!(
            Uuid::parse_str(step["id"].as_str().unwrap())
                .unwrap()
                .get_version_num(),
            7
        );
        add_comment(&pool, &b, json!({ "body": "c" }))
            .await
            .unwrap();
        add_comment(&pool, &routine, json!({ "body": "c" }))
            .await
            .unwrap();
        update(
            &pool,
            Kind::Task,
            &b.id,
            json!({ "labels": ["x"], "spaces": ["y"] }),
        )
        .await
        .unwrap();
        tick(&pool, "LIFE-5", None, "success").await.unwrap();
        crate::links::create(
            &pool,
            json!({ "type": "blocks", "from": "LIFE-4", "to": "LIFE-5" }),
        )
        .await
        .unwrap();
        delete(&pool, Kind::Task, &b.id).await.unwrap();
        for table in ["steps", "ticket_labels", "ticket_spaces", "ticket_links"] {
            assert_eq!(count(&pool, table).await, 0, "{table}");
        }
        assert_eq!(count(&pool, "labels").await, 0, "unused labels are dropped");
        assert_eq!(count(&pool, "ticket_comments").await, 1);
        delete(&pool, Kind::Routine, &routine.id).await.unwrap();
        for table in ["ticket_comments", "routine_ticks", "routine_schedules"] {
            assert_eq!(count(&pool, table).await, 0, "{table}");
        }
        for ticket in [&child, &a, &parent, &goal] {
            delete(&pool, ticket.kind, &ticket.id).await.unwrap();
        }
        assert_eq!(count(&pool, "tickets").await, 0);
        assert_eq!(count(&pool, "backlog_entries").await, 0);
        let error = delete(&pool, Kind::Goal, &goal.id).await.unwrap_err();
        assert_eq!(error.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn parents_follow_the_rules_and_refuse_cycles() {
        let pool = pool().await;
        let top = ticket(&pool, Kind::Goal, json!({ "name": "Goal" })).await; // LIFE-1
        let goal = ticket(
            &pool,
            Kind::Goal,
            json!({ "name": "Sub", "parent": "LIFE-1" }),
        )
        .await; // LIFE-2
        let outer = ticket(
            &pool,
            Kind::Task,
            json!({ "name": "A", "parent": "LIFE-2" }),
        )
        .await; // LIFE-3
        let middle = ticket(
            &pool,
            Kind::Task,
            json!({ "name": "B", "parent": "LIFE-3" }),
        )
        .await; // LIFE-4
        let inner = ticket(
            &pool,
            Kind::Task,
            json!({ "name": "C", "parent": "LIFE-4" }),
        )
        .await; // LIFE-5
        ticket(
            &pool,
            Kind::Routine,
            json!({ "name": "R", "parent": "LIFE-5" }),
        )
        .await; // LIFE-6
        let error = |result: Result<Value>| result.unwrap_err().1;
        let cycle = "A ticket cannot be its own ancestor";
        for (ticket, parent) in [
            (&outer, "LIFE-3"),  // itself
            (&outer, "LIFE-4"),  // its child
            (&outer, "life-5"),  // a deeper task
            (&top, "LIFE-2"),    // goal under its own subgoal
            (&middle, "LIFE-5"), // a task under its child
        ] {
            let result = update(&pool, ticket.kind, &ticket.id, json!({ "parent": parent }));
            assert_eq!(error(result.await), cycle, "{parent}");
        }
        assert_eq!(
            error(update(&pool, Kind::Goal, &goal.id, json!({ "parent": "LIFE-3" })).await),
            "LIFE-3 is a task, but parent needs a goal"
        );
        assert_eq!(
            error(
                create(
                    &pool,
                    Kind::Goal,
                    json!({ "name": "x", "parent": "LIFE-5" })
                )
                .await
            ),
            "LIFE-5 is a task, but parent needs a goal"
        );
        assert_eq!(
            error(
                create(
                    &pool,
                    Kind::Task,
                    json!({ "name": "x", "parent": "LIFE-6" })
                )
                .await
            ),
            "LIFE-6 is a routine, but parent needs a goal or task"
        );
        assert!(
            error(create(&pool, Kind::Routine, json!({ "name": "x" })).await).contains("parent")
        );

        // Unlimited depth, and steps and child tasks on one task.
        let deep = create(
            &pool,
            Kind::Task,
            json!({ "name": "D", "parent": "LIFE-5" }),
        )
        .await
        .unwrap();
        assert_eq!(deep["parent"], json!({ "kind": "task", "key": "LIFE-5" }));
        add_step(&pool, &middle, json!({ "text": "Own step" }))
            .await
            .unwrap();
        let routine = create(
            &pool,
            Kind::Routine,
            json!({ "name": "R2", "parent": "LIFE-4" }),
        )
        .await
        .unwrap();
        assert_eq!(
            routine["parent"],
            json!({ "kind": "task", "key": "LIFE-4" })
        );

        // Moving a subtree elsewhere is fine; the moved task goes last under its new parent.
        let moved = update(&pool, Kind::Task, &inner.id, json!({ "parent": "life-1" }))
            .await
            .unwrap();
        assert_eq!(moved["parent"], json!({ "kind": "goal", "key": "LIFE-1" }));
        assert_eq!(moved["position"], 1);
        let moved = update(&pool, Kind::Task, &middle.id, json!({ "parent": "LIFE-5" }))
            .await
            .unwrap();
        assert_eq!(moved["parent"], json!({ "kind": "task", "key": "LIFE-5" }));
        let moved = update(&pool, Kind::Goal, &goal.id, json!({ "parent": null }))
            .await
            .unwrap();
        assert_eq!(moved["parent"], Value::Null);
        let moved = update(&pool, Kind::Task, &outer.id, json!({ "parent": null }))
            .await
            .unwrap();
        assert_eq!(moved["parent"], Value::Null);
    }

    #[tokio::test]
    async fn routines_use_backlog_and_ticks_need_a_routine() {
        let pool = pool().await;
        ticket(&pool, Kind::Goal, json!({ "name": "Goal" })).await; // LIFE-1
        let routine = create(
            &pool,
            Kind::Routine,
            json!({ "name": "R", "parent": "LIFE-1", "status": "backlog", "labels": ["l"], "spaces": ["s"] }),
        )
        .await
        .unwrap();
        assert_eq!(
            (&routine["status"], &routine["labels"], &routine["spaces"]),
            (&json!("backlog"), &json!(["l"]), &json!(["s"]))
        );
        let error = create(
            &pool,
            Kind::Routine,
            json!({ "name": "R", "parent": "LIFE-1", "status": "draft" }),
        )
        .await
        .unwrap_err();
        assert_eq!(error.0, StatusCode::BAD_REQUEST);
        assert!(error.1.contains("'draft'"), "{}", error.1);

        let error = tick(&pool, "LIFE-1", None, "success").await.err().unwrap();
        assert_eq!(
            (error.0, error.1.as_str()),
            (
                StatusCode::BAD_REQUEST,
                "LIFE-1 is a goal, but a tick needs a routine"
            )
        );
        let first = tick(&pool, "LIFE-2", None, "success").await.unwrap();
        let second = tick(&pool, "LIFE-2", None, "fail").await.unwrap();
        assert_eq!(second.tick.value, "fail");
        assert_eq!(first.tick.date, second.tick.date);
        assert_eq!(
            count(&pool, "routine_ticks").await,
            1,
            "a second tick on a day updates it"
        );
        tick(&pool, "LIFE-2", None, "skip").await.unwrap();
        assert_eq!(count(&pool, "routine_ticks").await, 0);
    }

    async fn realm(pool: &SqlitePool, prefix: &str) {
        crate::realms::create(pool, json!({ "prefix": prefix, "name": prefix }))
            .await
            .unwrap();
    }

    async fn key(pool: &SqlitePool, kind: Kind, data: Value) -> String {
        super::create(pool, kind, data).await.unwrap()["key"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    async fn reference(pool: &SqlitePool, key: &str) -> TicketRef {
        find_key(&mut pool.acquire().await.unwrap(), key)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn top_level_tickets_need_a_realm_and_children_take_their_parents() {
        let pool = pool().await;
        let error = super::create(&pool, Kind::Goal, json!({ "name": "G" }))
            .await
            .unwrap_err();
        assert_eq!(
            (error.0, error.1.as_str()),
            (
                StatusCode::BAD_REQUEST,
                "realm is required for a ticket without a parent"
            )
        );
        let error = super::create(&pool, Kind::Task, json!({ "name": "T", "parent": null }))
            .await
            .unwrap_err();
        assert_eq!(error.1, "realm is required for a ticket without a parent");
        let error = super::create(&pool, Kind::Task, json!({ "name": "T", "realm": "NOPE" }))
            .await
            .unwrap_err();
        assert_eq!(
            (error.0, error.1.as_str()),
            (StatusCode::NOT_FOUND, "realm NOPE not found")
        );
        let error = super::create(&pool, Kind::Task, json!({ "name": "T", "realm": 3 }))
            .await
            .unwrap_err();
        assert_eq!(error.1, "realm must be a realm prefix such as LIFE");

        realm(&pool, "HMLB").await;
        let goal = key(&pool, Kind::Goal, json!({ "name": "G", "realm": "hmlb" })).await;
        let child = super::create(&pool, Kind::Task, json!({ "name": "C", "parent": goal }))
            .await
            .unwrap();
        assert_eq!(
            (&child["key"], &child["realm"]),
            (&json!("HMLB-2"), &json!("HMLB"))
        );
        let same = json!({ "name": "C2", "parent": "HMLB-2", "realm": "HMLB" });
        assert_eq!(key(&pool, Kind::Task, same).await, "HMLB-3");
        let error = super::create(
            &pool,
            Kind::Task,
            json!({ "name": "X", "parent": "HMLB-2", "realm": "LIFE" }),
        )
        .await
        .unwrap_err();
        assert_eq!(
            (error.0, error.1.as_str()),
            (
                StatusCode::BAD_REQUEST,
                "realm must be HMLB-2's realm: a child always takes its parent's realm"
            )
        );
        let routine = json!({ "name": "R", "parent": "HMLB-1" });
        assert_eq!(key(&pool, Kind::Routine, routine).await, "HMLB-4");
        let life = key(&pool, Kind::Task, json!({ "name": "L", "realm": "LIFE" })).await;
        assert_eq!(life, "LIFE-1", "each realm numbers from 1");

        // Parents stay within a realm, on update as on create.
        let task = reference(&pool, &life).await;
        let error = update(&pool, Kind::Task, &task.id, json!({ "parent": "HMLB-2" }))
            .await
            .unwrap_err();
        assert_eq!(
            (error.0, error.1.as_str()),
            (
                StatusCode::CONFLICT,
                "HMLB-2 is in HMLB, but LIFE-1 is in Life: a parent and its child must be in the same realm"
            )
        );
        let moved = update(
            &pool,
            Kind::Task,
            &reference(&pool, "HMLB-3").await.id,
            json!({ "parent": "HMLB-1" }),
        )
        .await
        .unwrap();
        assert_eq!(moved["parent"]["key"], "HMLB-1", "same-realm attach works");

        // Backlog lists belong to a realm too.
        let error = create(&pool, Kind::BacklogList, json!({ "name": "No realm" }))
            .await
            .unwrap_err();
        assert_eq!(error.1, "realm is required");
        let list = create(
            &pool,
            Kind::BacklogList,
            json!({ "name": "Life list", "realm": "LIFE" }),
        )
        .await
        .unwrap();
        assert_eq!(list["realm"], "LIFE");
        let error = super::create(
            &pool,
            Kind::Task,
            json!({ "name": "X", "realm": "HMLB", "backlog_list_id": list["id"] }),
        )
        .await
        .unwrap_err();
        assert_eq!(error.0, StatusCode::CONFLICT);
        let hmlb = reference(&pool, "HMLB-2").await;
        let error = update(
            &pool,
            Kind::Task,
            &hmlb.id,
            json!({ "backlog_list_id": list["id"] }),
        )
        .await
        .unwrap_err();
        assert_eq!(error.0, StatusCode::CONFLICT);
        let error = move_backlog(
            &pool,
            json!({ "key": "HMLB-2", "index": 0, "list_id": list["id"] }),
        )
        .await
        .unwrap_err();
        assert_eq!(error.0, StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn a_moved_tree_goes_to_the_end_of_the_destination_backlog() {
        let pool = pool().await;
        crate::realms::create(&pool, json!({ "prefix": "LAB", "name": "Lab" }))
            .await
            .unwrap();
        // The moved tasks are older than the destination's rows, which have no stored position.
        create(&pool, Kind::Task, json!({ "name": "Moved" }))
            .await
            .unwrap();
        create(
            &pool,
            Kind::Task,
            json!({ "name": "Moved child", "parent": "LIFE-1" }),
        )
        .await
        .unwrap();
        for name in ["Lab one", "Lab two"] {
            create(&pool, Kind::Task, json!({ "name": name, "realm": "LAB" }))
                .await
                .unwrap();
        }
        sqlx::query("UPDATE backlog_entries SET position = NULL")
            .execute(&pool)
            .await
            .unwrap();
        let root = reference(&pool, "LIFE-1").await;
        update(&pool, Kind::Task, &root.id, json!({ "realm": "LAB" }))
            .await
            .unwrap();
        let page = crate::pages::backlog(&pool, None, Some("LAB"))
            .await
            .unwrap();
        let names = (page["general"].as_array().unwrap().iter())
            .map(|row| row["name"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            ["Lab one", "Lab two", "Moved"],
            "the child is nested under its backlog parent"
        );
        crate::writes::update(&pool, Kind::Task, &root.id, json!({ "status": "todo" }))
            .await
            .unwrap();
        let page = crate::pages::backlog(&pool, None, Some("LAB"))
            .await
            .unwrap();
        let last = page["general"].as_array().unwrap().last().unwrap()["name"].clone();
        assert_eq!(last, "Moved child");
    }

    #[tokio::test]
    async fn a_write_by_key_rechecks_the_key_inside_its_transaction() {
        let pool = pool().await;
        crate::realms::create(&pool, json!({ "prefix": "LAB", "name": "Lab" }))
            .await
            .unwrap();
        create(&pool, Kind::Goal, json!({ "name": "Root" }))
            .await
            .unwrap();
        create(
            &pool,
            Kind::Task,
            json!({ "name": "Child", "parent": "LIFE-1" }),
        )
        .await
        .unwrap();
        // Requests resolve LIFE-1 and LIFE-2, then a root move commits before their writes run.
        let (root, child) = (
            reference(&pool, "LIFE-1").await,
            reference(&pool, "LIFE-2").await,
        );
        update(&pool, Kind::Goal, &root.id, json!({ "realm": "LAB" }))
            .await
            .unwrap();
        let refused = |result: Result<()>| {
            let error = result.unwrap_err();
            (error.0.as_u16(), error.1)
        };
        let gone = (404, "LIFE-1 not found".to_owned());
        assert_eq!(refused(delete_ticket(&pool, &root).await), gone);
        assert_eq!(
            refused(
                update_ticket(&pool, &root, json!({ "name": "X" }))
                    .await
                    .map(drop)
            ),
            gone
        );
        assert_eq!(
            refused(
                add_comment(&pool, &root, json!({ "body": "Hi" }))
                    .await
                    .map(drop)
            ),
            gone
        );
        let keys = json!({ "keys": ["LAB-2"] });
        assert_eq!(refused(reorder_children(&pool, &root, &keys).await), gone);
        let gone = (404, "LIFE-2 not found".to_owned());
        assert_eq!(
            refused(
                add_step(&pool, &child, json!({ "text": "S" }))
                    .await
                    .map(drop)
            ),
            gone
        );
        assert_eq!(
            refused(
                add_steps(&pool, &child, vec![json!({ "text": "S" })])
                    .await
                    .map(drop)
            ),
            gone
        );
        assert_eq!(
            refused(reorder_steps(&pool, &child, json!({ "step_ids": [] })).await),
            gone
        );
        // The moved tree is untouched, and its new keys still work.
        let moved = reference(&pool, "LAB-1").await;
        assert_eq!(moved.id, root.id);
        let name = crate::db::entity(&mut pool.acquire().await.unwrap(), Kind::Goal, &root.id)
            .await
            .unwrap()["name"]
            .clone();
        assert_eq!(name, "Root");
        delete_ticket(&pool, &reference(&pool, "LAB-2").await)
            .await
            .unwrap();
        // A prefix change retires the old prefix; its keys are refused the same way.
        let lab = reference(&pool, "LAB-1").await;
        crate::realms::update(&pool, "LAB", json!({ "prefix": "HOME" }))
            .await
            .unwrap();
        assert_eq!(
            refused(delete_ticket(&pool, &lab).await),
            (404, "LAB-1 not found".to_owned())
        );
        delete_ticket(&pool, &reference(&pool, "HOME-1").await)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn moving_a_root_rekeys_its_whole_tree_and_comments_each_old_key() {
        let pool = pool().await;
        realm(&pool, "HMLB").await;
        key(
            &pool,
            Kind::Task,
            json!({ "name": "Already there", "realm": "HMLB" }),
        )
        .await; // HMLB-1
        let goal = key(&pool, Kind::Goal, json!({ "name": "G", "realm": "LIFE" })).await; // LIFE-1
        let parent = key(&pool, Kind::Task, json!({ "name": "P", "parent": goal })).await; // LIFE-2
        let leaf = key(
            &pool,
            Kind::Task,
            json!({ "name": "Leaf", "parent": parent }),
        )
        .await; // LIFE-3
        key(
            &pool,
            Kind::Routine,
            json!({ "name": "R", "parent": parent }),
        )
        .await; // LIFE-4
        let other = key(
            &pool,
            Kind::Task,
            json!({ "name": "Other", "realm": "LIFE" }),
        )
        .await; // LIFE-5
        let list = create(
            &pool,
            Kind::BacklogList,
            json!({ "name": "L", "realm": "LIFE" }),
        )
        .await
        .unwrap();
        let leaf_ref = reference(&pool, &leaf).await;
        update(
            &pool,
            Kind::Task,
            &leaf_ref.id,
            json!({ "backlog_list_id": list["id"] }),
        )
        .await
        .unwrap();
        add_step(&pool, &leaf_ref, json!({ "text": "Step" }))
            .await
            .unwrap();
        crate::links::create(
            &pool,
            json!({ "type": "blocks", "from": other, "to": leaf }),
        )
        .await
        .unwrap();
        let ids = async |keys: &[&str]| {
            let mut ids = Vec::new();
            for key in keys {
                ids.push(reference(&pool, key).await.id);
            }
            ids
        };
        let before = ids(&["LIFE-1", "LIFE-2", "LIFE-3", "LIFE-4"]).await;
        let goal_ref = reference(&pool, &goal).await;

        // Only a root moves, alone, and never with a parent change.
        let child = reference(&pool, &parent).await;
        let error = update(&pool, Kind::Task, &child.id, json!({ "realm": "HMLB" }))
            .await
            .unwrap_err();
        assert_eq!(
            (error.0, error.1.as_str()),
            (
                StatusCode::BAD_REQUEST,
                "LIFE-2 belongs to its parent's realm; move the top-level ticket to move the whole tree"
            )
        );
        let error = update(
            &pool,
            Kind::Goal,
            &goal_ref.id,
            json!({ "realm": "HMLB", "parent": null }),
        )
        .await
        .unwrap_err();
        assert_eq!(
            error.1,
            "Change the realm and the parent in separate requests"
        );
        let same = update(
            &pool,
            Kind::Task,
            &child.id,
            json!({ "realm": "LIFE", "name": "P2" }),
        )
        .await
        .unwrap();
        assert_eq!(
            same["key"], "LIFE-2",
            "naming the current realm moves nothing"
        );

        let moved = update(&pool, Kind::Goal, &goal_ref.id, json!({ "realm": "hmlb" }))
            .await
            .unwrap();
        assert_eq!(
            (&moved["key"], &moved["realm"]),
            (&json!("HMLB-2"), &json!("HMLB"))
        );
        // Parents first, then children in their order: the same ids under new keys.
        assert_eq!(ids(&["HMLB-2", "HMLB-3", "HMLB-4", "HMLB-5"]).await, before);
        for old in ["LIFE-1", "LIFE-2", "LIFE-3", "LIFE-4"] {
            let error = find_key(&mut pool.acquire().await.unwrap(), old)
                .await
                .unwrap_err();
            assert_eq!(error.0, StatusCode::NOT_FOUND, "{old}");
        }
        let bodies: Vec<String> =
            sqlx::query_scalar("SELECT body FROM ticket_comments ORDER BY body")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(
            bodies,
            [
                "Migrated: LIFE-1 -> HMLB-2",
                "Migrated: LIFE-2 -> HMLB-3",
                "Migrated: LIFE-3 -> HMLB-4",
                "Migrated: LIFE-4 -> HMLB-5",
            ]
        );
        let entry: (Option<String>, Option<i64>) =
            sqlx::query_as("SELECT list_id, position FROM backlog_entries WHERE ticket_id = ?")
                .bind(&leaf_ref.id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(
            entry,
            (None, Some(3)),
            "the leaf leaves Life's list for the end of the general Backlog, after the other moved tasks"
        );
        let detail = crate::pages::detail(&pool, &leaf_ref).await.unwrap();
        assert_eq!(detail["steps"].as_array().unwrap().len(), 1);
        assert_eq!(
            detail["links"][0]["item"]["key"], "LIFE-5",
            "links can cross realms"
        );
        assert_eq!(detail["breadcrumb"][0]["key"], "HMLB-2");
        // Life's numbers are never handed out again.
        assert_eq!(
            key(
                &pool,
                Kind::Task,
                json!({ "name": "Next", "realm": "LIFE" })
            )
            .await,
            "LIFE-6"
        );

        // A failure part-way through leaves the whole tree where it was.
        sqlx::query(
            "CREATE TRIGGER fail_move BEFORE INSERT ON ticket_comments
             WHEN NEW.body = 'Migrated: HMLB-4 -> LIFE-9' BEGIN SELECT RAISE(ABORT, 'injected'); END",
        )
        .execute(&pool)
        .await
        .unwrap();
        let sequences = async || -> Vec<i64> {
            sqlx::query_scalar("SELECT last_number FROM key_sequences ORDER BY realm")
                .fetch_all(&pool)
                .await
                .unwrap()
        };
        let (numbers, comments) = (sequences().await, count(&pool, "ticket_comments").await);
        let error = update(&pool, Kind::Goal, &goal_ref.id, json!({ "realm": "LIFE" }))
            .await
            .unwrap_err();
        assert_eq!(error.0, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(ids(&["HMLB-2", "HMLB-3", "HMLB-4", "HMLB-5"]).await, before);
        assert_eq!(
            (sequences().await, count(&pool, "ticket_comments").await),
            (numbers, comments)
        );
    }
}
