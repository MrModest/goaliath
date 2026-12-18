use std::collections::BTreeMap;

use axum::http::StatusCode;
use chrono::{NaiveDate, NaiveTime, SecondsFormat, Utc};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};
use sqlx::{QueryBuilder, Sqlite, SqliteConnection, SqlitePool};

use crate::{
    db::{
        BacklogMember, Error, Kind, ParentRef, Parents, Result, Routine, backlog_members, entity,
        exists,
    },
    logic::{Calendar, DayTick, today},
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
const PROJECT_STATUSES: &[&str] = &[
    "backlog",
    "todo",
    "in_progress",
    "paused",
    "blocked",
    "done",
    "cancelled",
];
const ROUTINE_STATUSES: &[&str] = &["draft", "paused", "building", "accomplished", "failed"];
const STEP_STATUSES: &[&str] = &["todo", "wip", "done", "skip"];
const COLORS: &[&str] = &[
    "red", "orange", "yellow", "green", "teal", "blue", "violet", "pink",
];
const ENVIRONMENT_COLORS: &[&str] = &[
    "orange", "blue", "teal", "violet", "slate", "amber", "rose", "green",
];
const ICON_PATTERN: &str = "^[A-Z][A-Za-z0-9]{1,40}$";
pub const TICK_VALUES: &[&str] = &["success", "fail", "skip"];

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
    Parent,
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
            Self::Parent => "an object",
            Self::Weekdays => "an array of integers from 1 to 7",
            Self::EnvironmentIds => "an array of integers",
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
        Kind::Goal => vec![
            field("color", Choice(COLORS)),
            field("status", Choice(GOAL_STATUSES)),
        ],
        Kind::Project => vec![
            nullable("parent", Parent),
            field("status", Choice(PROJECT_STATUSES)),
            nullable("backlog_list_id", Integer),
        ],
        Kind::Task => vec![
            nullable("parent", Parent),
            nullable("deadline", Date),
            field("status", Choice(ACTIVE_STATUSES)),
            nullable("backlog_list_id", Integer),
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
                fields.push(field("task_id", Integer));
            }
            fields
        }
        Kind::Routine => vec![
            required("parent", Parent),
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
            if !creating {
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
    if matches!(
        kind,
        Kind::Goal | Kind::Project | Kind::Task | Kind::Routine
    ) {
        fields.extend([
            required("name", Text),
            field("description", Text),
            field("pinned", Flag),
        ]);
    }
    if matches!(kind, Kind::Goal | Kind::Project | Kind::Task) {
        fields.extend([field("labels", Tags), field("spaces", Tags)]);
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
            Text => json!({ "type": "string" }),
            Icon => json!({ "type": "string", "pattern": ICON_PATTERN }),
            Choice(options) => json!({ "type": "string", "enum": options }),
            Flag => json!({ "type": "boolean" }),
            Integer => json!({ "type": "integer" }),
            Positive => json!({ "type": "integer", "minimum": 1 }),
            Date => json!({ "type": "string", "format": "date" }),
            Time => json!({ "type": "string", "pattern": "^([01][0-9]|2[0-3]):[0-5][0-9]$" }),
            Parent => object_schema(
                json!({
                    "kind": { "enum": ["goal", "project"] }, "id": { "type": "integer" },
                    "key": { "type": "string" },
                }),
                &[],
            ),
            EnvironmentIds => json!({ "type": "array", "items": { "type": "integer" } }),
            Tags => json!({ "type": "array", "items": { "type": "string" } }),
            Weekdays => {
                json!({ "type": "array", "items": { "type": "integer", "minimum": 1, "maximum": 7 } })
            }
        };
        if let Some(description) = match field.name {
            "parent" if field.nullable => Some(
                "Use {kind, id} or {key} (such as P-2) for a goal or project, or null to remove the parent.",
            ),
            "parent" => Some("Use {kind, id} or {key} (such as P-2) for a goal or project."),
            "due" | "deadline" | "anchor_date" => Some("Date in YYYY-MM-DD format."),
            "environment_ids" => {
                Some("Replaces the whole set of environment IDs. Send [] to clear it.")
            }
            "backlog_list_id" => {
                Some("Append to this backlog list. Use null for the general backlog.")
            }
            "task_id" => Some("Move the step to the end of this task."),
            "labels" => Some(
                "Replaces the whole set of labels. Whitespace inside a label becomes '-'; labels match case-insensitively and reuse the existing casing. Send [] to clear it.",
            ),
            "spaces" => Some(
                "Replaces the item's own spaces (scopes such as homelab or household), normalized like labels. Children inherit them: an item's effective spaces are its own plus every ancestor's, and a child can add spaces but not remove inherited ones. Send [] to clear it.",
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

async fn validate_parent(
    conn: &mut SqliteConnection,
    parent: ParentRef,
    project: Option<i64>,
) -> Result<()> {
    exists(conn, parent.kind, parent.id).await?;
    if let Some(id) = project.filter(|_| parent.kind == Kind::Project) {
        let cycle: bool = sqlx::query_scalar(
            "WITH RECURSIVE ancestors(id) AS (
                 SELECT ? UNION
                 SELECT p.parent_project_id FROM ancestors a JOIN projects p ON p.id = a.id
                 WHERE p.parent_project_id IS NOT NULL
             ) SELECT EXISTS (SELECT 1 FROM ancestors WHERE id = ?)",
        )
        .bind(parent.id)
        .bind(id)
        .fetch_one(conn)
        .await?;
        if cycle {
            return Err(Error::invalid("A project cannot be its own ancestor"));
        }
    }
    Ok(())
}

type Columns = Vec<(&'static str, Value)>;

/// Separate from the item's own columns: replaced after the row is written.
#[derive(Default)]
struct Relations {
    environment_ids: Option<Vec<i64>>,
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

/// Replaces an item's `labels` or `spaces` (`table`) with `names`.
pub async fn replace_labels(
    conn: &mut SqliteConnection,
    kind: Kind,
    id: i64,
    table: &str,
    names: Vec<String>,
) -> Result<()> {
    let column = kind.comment_column()?;
    let tag_id = tag_id(table);
    sqlx::query(&format!("DELETE FROM item_{table} WHERE {column} = ?"))
        .bind(id)
        .execute(&mut *conn)
        .await?;
    for name in names {
        sqlx::query(&format!(
            "INSERT INTO {table} (name) VALUES (?) ON CONFLICT (name) DO NOTHING"
        ))
        .bind(&name)
        .execute(&mut *conn)
        .await?;
        sqlx::query(&format!(
            "INSERT INTO item_{table} ({tag_id}, {column}) SELECT id, ? FROM {table} WHERE name = ?"
        ))
        .bind(id)
        .bind(&name)
        .execute(&mut *conn)
        .await?;
    }
    drop_unused_labels(conn).await
}

/// Deletes labels and spaces that no item uses.
async fn drop_unused_labels(conn: &mut SqliteConnection) -> Result<()> {
    for table in ["labels", "spaces"] {
        let tag_id = tag_id(table);
        sqlx::query(&format!(
            "DELETE FROM {table} WHERE NOT EXISTS (SELECT 1 FROM item_{table} WHERE {tag_id} = {table}.id)"
        ))
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

async fn write_relations(
    conn: &mut SqliteConnection,
    kind: Kind,
    id: i64,
    relations: Relations,
) -> Result<()> {
    if let Some(ids) = relations.environment_ids {
        replace_step_environments(conn, id, ids).await?;
    }
    for (table, names) in relations.tags {
        replace_labels(conn, kind, id, table, names).await?;
    }
    Ok(())
}

async fn columns(
    conn: &mut SqliteConnection,
    kind: Kind,
    id: Option<i64>,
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
        if field.required && value.is_null() {
            return Err(Error::required(name));
        }
        if matches!(field.input, Input::Parent) {
            let parent = if field.nullable && value.is_null() {
                None
            } else {
                let object = value.as_object().ok_or_else(invalid)?;
                if let Some(key) = object
                    .keys()
                    .find(|key| !matches!(key.as_str(), "kind" | "id"))
                {
                    return Err(Error::invalid(format!("Unknown field parent.{key}")));
                }
                let parent = ParentRef {
                    kind: Kind::parse(
                        &decode_argument::<String>(&value["kind"], "parent.kind", "a string")?,
                        " for parent",
                        &[Kind::Goal, Kind::Project],
                    )?,
                    id: decode_argument(&value["id"], "parent.id", "an integer")?,
                };
                validate_parent(conn, parent, id.filter(|_| kind == Kind::Project)).await?;
                Some(parent)
            };
            columns.extend([
                (
                    "parent_goal_id",
                    json!(parent.filter(|p| p.kind == Kind::Goal).map(|p| p.id)),
                ),
                (
                    "parent_project_id",
                    json!(parent.filter(|p| p.kind == Kind::Project).map(|p| p.id)),
                ),
            ]);
            continue;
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
        if let Some(value) = value.as_i64() {
            match name {
                "backlog_list_id" => exists(conn, Kind::BacklogList, value).await?,
                "task_id" => exists(conn, Kind::Task, value).await?,
                _ => {}
            }
        }
        if name == "pinned" && id.is_none() && value == true {
            columns.push(("pinned_at", json!(timestamp)));
        }
        columns.push((name, value));
    }
    Ok((columns, relations))
}

async fn replace_step_environments(
    conn: &mut SqliteConnection,
    step_id: i64,
    environment_ids: Vec<i64>,
) -> Result<()> {
    let ids = json!(environment_ids).to_string();
    let unknown: Option<i64> = sqlx::query_scalar(
        "SELECT requested.value FROM json_each(?) AS requested
         WHERE NOT EXISTS (SELECT 1 FROM environments WHERE id = requested.value)
         LIMIT 1",
    )
    .bind(&ids)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(id) = unknown {
        return Err(Kind::Environment.missing(id));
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

async fn next_step_position(conn: &mut SqliteConnection, task_id: i64) -> Result<i64> {
    Ok(
        sqlx::query_scalar("SELECT coalesce(max(position), -1) + 1 FROM steps WHERE task_id = ?")
            .bind(task_id)
            .fetch_one(conn)
            .await?,
    )
}

/// The parent named by `parent_goal_id` / `parent_project_id` in `columns`, if the write sets one.
fn parent_in(columns: &Columns) -> Option<Option<ParentRef>> {
    let column = |name| {
        columns
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.as_i64())
    };
    let goal = column("parent_goal_id")?;
    let project = column("parent_project_id").flatten();
    Some(
        goal.map(|id| ParentRef {
            kind: Kind::Goal,
            id,
        })
        .or(project.map(|id| ParentRef {
            kind: Kind::Project,
            id,
        })),
    )
}

async fn next_child_position(conn: &mut SqliteConnection, parent: ParentRef) -> Result<i64> {
    let column = format!("parent_{}_id", parent.kind.name());
    let sql = format!(
        "SELECT coalesce(max(position), -1) + 1 FROM (
             SELECT position FROM projects WHERE {column} = ?1
             UNION ALL SELECT position FROM tasks WHERE {column} = ?1
             UNION ALL SELECT position FROM routines WHERE {column} = ?1
         )"
    );
    Ok(sqlx::query_scalar(&sql)
        .bind(parent.id)
        .fetch_one(conn)
        .await?)
}

async fn append_backlog(conn: &mut SqliteConnection, list_id: Option<i64>) -> Result<usize> {
    let members = backlog_members(conn)
        .await?
        .into_iter()
        .filter(|item| item.list_id == list_id)
        .collect::<Vec<_>>();
    set_backlog_positions(conn, &members).await?;
    Ok(members.len())
}

fn pins_task(kind: Kind, columns: &Columns) -> bool {
    kind == Kind::Task
        && columns
            .iter()
            .any(|(name, value)| *name == "pinned" && *value == true)
}

/// Pinning a task puts it on the Board, so a backlog task becomes todo (REST and MCP alike).
async fn start_pinned_task(conn: &mut SqliteConnection, id: i64) -> Result<()> {
    sqlx::query("UPDATE tasks SET status = 'todo' WHERE id = ? AND status = 'backlog'")
        .bind(id)
        .execute(conn)
        .await?;
    Ok(())
}

pub async fn create(pool: &SqlitePool, kind: Kind, data: Value) -> Result<Value> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let item = insert(&mut tx, kind, data, None).await?;
    tx.commit().await?;
    Ok(item)
}

pub async fn insert(
    conn: &mut SqliteConnection,
    kind: Kind,
    data: Value,
    owner: Option<ParentRef>,
) -> Result<Value> {
    let timestamp = now();
    let (mut columns, relations) = columns(conn, kind, None, data, &timestamp).await?;
    let pins = pins_task(kind, &columns);
    match kind {
        Kind::Step => {
            let task = owner.expect("a new step needs a task").id;
            exists(conn, Kind::Task, task).await?;
            let position = next_step_position(conn, task).await?;
            columns.extend([("task_id", json!(task)), ("position", json!(position))]);
        }
        Kind::Comment => {
            let owner = owner.expect("a new comment needs an owner");
            let column = owner.kind.comment_column()?;
            exists(conn, owner.kind, owner.id).await?;
            columns.push((column, json!(owner.id)));
        }
        Kind::BacklogList => {
            let position: i64 =
                sqlx::query_scalar("SELECT coalesce(max(position), -1) + 1 FROM backlog_lists")
                    .fetch_one(&mut *conn)
                    .await?;
            columns.push(("position", json!(position)));
        }
        Kind::Routine if !columns.iter().any(|(name, _)| *name == "anchor_date") => {
            columns.push(("anchor_date", json!(today())));
        }
        Kind::Project | Kind::Task => {
            let list = columns
                .iter()
                .find(|(name, _)| *name == "backlog_list_id")
                .and_then(|(_, value)| value.as_i64());
            columns.push(("backlog_position", json!(append_backlog(conn, list).await?)));
        }
        _ => {}
    }
    if let Some(Some(parent)) = parent_in(&columns) {
        columns.push(("position", json!(next_child_position(conn, parent).await?)));
    }
    let names = columns
        .iter()
        .map(|(name, _)| *name)
        .collect::<Vec<_>>()
        .join(", ");
    let mut query = QueryBuilder::new(format!("INSERT INTO {} ({names}) VALUES (", kind.table()));
    for (i, (_, value)) in columns.into_iter().enumerate() {
        if i > 0 {
            query.push(", ");
        }
        bind(&mut query, value);
    }
    query.push(")");
    let id = query.build().execute(&mut *conn).await?.last_insert_rowid();
    if pins {
        start_pinned_task(conn, id).await?;
    }
    write_relations(conn, kind, id, relations).await?;
    entity(conn, kind, id).await
}

pub async fn update(pool: &SqlitePool, kind: Kind, id: i64, data: Value) -> Result<Value> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    exists(&mut tx, kind, id).await?;
    let timestamp = now();
    let (mut columns, relations) = columns(&mut tx, kind, Some(id), data, &timestamp).await?;
    let pins = pins_task(kind, &columns);
    if let Some(task_id) = columns
        .iter()
        .find(|(name, _)| *name == "task_id")
        .and_then(|(_, value)| value.as_i64())
    {
        let current: i64 = sqlx::query_scalar("SELECT task_id FROM steps WHERE id = ?")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
        if current != task_id {
            columns.push((
                "position",
                json!(next_step_position(&mut tx, task_id).await?),
            ));
        }
    }
    if let Some(Some(parent)) = parent_in(&columns) {
        let sql = format!(
            "SELECT parent_goal_id, parent_project_id FROM {} WHERE id = ?",
            kind.table()
        );
        let current: Parents = sqlx::query_as(&sql).bind(id).fetch_one(&mut *tx).await?;
        if current.get() != Some(parent) {
            columns.push((
                "position",
                json!(next_child_position(&mut tx, parent).await?),
            ));
        }
    }
    if let Some((_, value)) = columns.iter().find(|(name, _)| *name == "backlog_list_id") {
        let list = value.as_i64();
        let sql = format!("SELECT backlog_list_id FROM {} WHERE id = ?", kind.table());
        let current: Option<i64> = sqlx::query_scalar(&sql)
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
        if current != list {
            columns.push((
                "backlog_position",
                json!(append_backlog(&mut tx, list).await?),
            ));
        }
    }
    if !matches!(kind, Kind::Environment | Kind::BacklogList) {
        columns.push(("updated_at", json!(timestamp)));
    }
    if columns.is_empty() {
        return entity(&mut tx, kind, id).await;
    }
    let mut query = QueryBuilder::new(format!("UPDATE {} SET ", kind.table()));
    for (i, (name, value)) in columns.into_iter().enumerate() {
        if i > 0 {
            query.push(", ");
        }
        if name == "pinned" {
            if value == true {
                query
                    .push("pinned_at = coalesce(pinned_at, ")
                    .push_bind(timestamp.clone())
                    .push("), ");
            } else {
                query.push("pinned_at = NULL, ");
            }
        }
        query.push(name).push(" = ");
        bind(&mut query, value);
    }
    query.push(" WHERE id = ").push_bind(id);
    query.build().execute(&mut *tx).await?;
    if pins {
        start_pinned_task(&mut tx, id).await?;
    }
    write_relations(&mut tx, kind, id, relations).await?;
    let item = entity(&mut tx, kind, id).await?;
    tx.commit().await?;
    Ok(item)
}

pub async fn add_step(pool: &SqlitePool, task_id: i64, data: Value) -> Result<Value> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let item = insert(
        &mut tx,
        Kind::Step,
        data,
        Some(ParentRef {
            kind: Kind::Task,
            id: task_id,
        }),
    )
    .await?;
    tx.commit().await?;
    Ok(item)
}

pub async fn add_steps(pool: &SqlitePool, task_id: i64, steps: Vec<Value>) -> Result<Vec<Value>> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    exists(&mut tx, Kind::Task, task_id).await?;
    let owner = Some(ParentRef {
        kind: Kind::Task,
        id: task_id,
    });
    let mut items = Vec::with_capacity(steps.len());
    for step in steps {
        items.push(insert(&mut tx, Kind::Step, step, owner).await?);
    }
    tx.commit().await?;
    Ok(items)
}

pub async fn add_comment(pool: &SqlitePool, kind: Kind, id: i64, data: Value) -> Result<Value> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let item = insert(&mut tx, Kind::Comment, data, Some(ParentRef { kind, id })).await?;
    tx.commit().await?;
    Ok(item)
}

async fn delete_counts(conn: &mut SqliteConnection) -> Result<Vec<(&'static str, i64)>> {
    // shortcut: count the actual rows removed by SQLite; use per-subtree counts if the database grows.
    let mut counts = Vec::new();
    for table in [
        "goals",
        "projects",
        "tasks",
        "steps",
        "routines",
        "comments",
        "routine_ticks",
        "step_environments",
        "item_labels",
        "item_spaces",
        "environments",
        "backlog_lists",
        "links",
    ] {
        let count = sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
            .fetch_one(&mut *conn)
            .await?;
        counts.push((table, count));
    }
    Ok(counts)
}

pub async fn delete(pool: &SqlitePool, kind: Kind, id: i64) -> Result<BTreeMap<&'static str, i64>> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    if matches!(kind, Kind::Goal | Kind::Project) {
        let name = kind.name();
        let mut children = Vec::new();
        for child in [Kind::Project, Kind::Task, Kind::Routine] {
            let table = child.table();
            let sql = format!("SELECT count(*) FROM {table} WHERE parent_{name}_id = ?");
            let count: i64 = sqlx::query_scalar(&sql)
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
            if count > 0 {
                let noun = if count == 1 { child.name() } else { table };
                children.push(format!("{count} {noun}"));
            }
        }
        if !children.is_empty() {
            return Err(Error(
                StatusCode::CONFLICT,
                format!(
                    "{name} {id} has {}; move or delete them first",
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
        for table in ["projects", "tasks"] {
            let sql = format!(
                "UPDATE {table} SET backlog_list_id = NULL, backlog_position = NULL WHERE backlog_list_id = ?"
            );
            sqlx::query(&sql).bind(id).execute(&mut *tx).await?;
        }
    }
    let before = delete_counts(&mut tx).await?;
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
    let after = delete_counts(&mut tx).await?;
    let deleted = before
        .into_iter()
        .zip(after)
        .filter_map(|((table, before), (_, after))| {
            (before != after).then_some((table, before - after))
        })
        .collect();
    drop_unused_labels(&mut tx).await?;
    tx.commit().await?;
    Ok(deleted)
}

pub async fn reorder_steps(pool: &SqlitePool, task_id: i64, data: Value) -> Result<()> {
    let ids: Vec<i64> = argument(&data, "step_ids", "an array of integers")?;
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    exists(&mut tx, Kind::Task, task_id).await?;
    let existing: Vec<i64> =
        sqlx::query_scalar("SELECT id FROM steps WHERE task_id = ? ORDER BY id")
            .bind(task_id)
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

/// Sets the manual order of a goal's or project's direct children. `items` must list every
/// child project, task and routine exactly once.
pub async fn reorder_children(pool: &SqlitePool, parent: ParentRef, data: &Value) -> Result<()> {
    let items: Vec<Value> = argument(data, "items", "an array of {kind, id} objects")?;
    let mut given = Vec::with_capacity(items.len());
    for item in &items {
        let kind = Kind::parse(
            &decode_argument::<String>(&item["kind"], "items.kind", "a string")?,
            " for child",
            &[Kind::Project, Kind::Task, Kind::Routine],
        )?;
        given.push((
            kind.name().to_owned(),
            decode_argument::<i64>(&item["id"], "items.id", "an integer")?,
        ));
    }
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    exists(&mut tx, parent.kind, parent.id).await?;
    let column = format!("parent_{}_id", parent.kind.name());
    let mut existing: Vec<(String, i64)> = sqlx::query_as(&format!(
        "SELECT 'project', id FROM projects WHERE {column} = ?1
         UNION ALL SELECT 'task', id FROM tasks WHERE {column} = ?1
         UNION ALL SELECT 'routine', id FROM routines WHERE {column} = ?1"
    ))
    .bind(parent.id)
    .fetch_all(&mut *tx)
    .await?;
    existing.sort_unstable();
    let mut sorted = given.clone();
    sorted.sort_unstable();
    if sorted != existing {
        return Err(Error::invalid(format!(
            "items must contain every child of the {} exactly once",
            parent.kind.name()
        )));
    }
    for (position, (kind, id)) in given.into_iter().enumerate() {
        sqlx::query(&format!("UPDATE {kind}s SET position = ? WHERE id = ?"))
            .bind(position as i64)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn set_backlog_positions(
    conn: &mut SqliteConnection,
    members: &[BacklogMember],
) -> Result<()> {
    for (position, member) in members.iter().enumerate() {
        let sql = format!(
            "UPDATE {} SET backlog_position = ? WHERE id = ?",
            member.kind.table()
        );
        sqlx::query(&sql)
            .bind(position as i64)
            .bind(member.id)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

pub async fn move_backlog(pool: &SqlitePool, data: Value) -> Result<()> {
    let kind = Kind::parse(
        &argument::<String>(&data, "kind", "a string")?,
        " for backlog move",
        &[Kind::Project, Kind::Task],
    )?;
    let id = argument(&data, "id", "an integer")?;
    let index: i64 = argument(&data, "index", "an integer")?;
    let list_id = match data.get("list_id") {
        None => return Err(Error::required("list_id")),
        Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_i64()
                .ok_or_else(|| Error::expected("list_id", "an integer or null"))?,
        ),
    };
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    exists(&mut tx, kind, id).await?;
    if let Some(id) = list_id {
        exists(&mut tx, Kind::BacklogList, id).await?;
    }
    let members = backlog_members(&mut tx).await?;
    if !members
        .iter()
        .any(|item| item.kind == kind && item.id == id)
    {
        return Err(Error::invalid(
            "Only projects and tasks in backlog status belong to the backlog",
        ));
    }
    let mut target = members
        .into_iter()
        .filter(|item| item.list_id == list_id && (item.kind != kind || item.id != id))
        .collect::<Vec<_>>();
    target.insert(
        index.clamp(0, target.len() as i64) as usize,
        BacklogMember { kind, id, list_id },
    );
    let sql = format!(
        "UPDATE {} SET backlog_list_id = ? WHERE id = ?",
        kind.table()
    );
    sqlx::query(&sql)
        .bind(list_id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    set_backlog_positions(&mut tx, &target).await?;
    tx.commit().await?;
    Ok(())
}

#[derive(Serialize)]
pub struct TickResult {
    pub tick: DayTick,
    pub streak: usize,
}

pub async fn tick(
    pool: &SqlitePool,
    id: i64,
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
    let routine: Routine = sqlx::query_as("SELECT * FROM routines WHERE id = ?")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| Kind::Routine.missing(id))?;
    if value == "skip" {
        sqlx::query("DELETE FROM routine_ticks WHERE routine_id = ? AND date = ?")
            .bind(id)
            .bind(day)
            .execute(&mut *tx)
            .await?;
    } else {
        sqlx::query(
            "INSERT INTO routine_ticks (routine_id, date, value, ticked_at) VALUES (?, ?, ?, ?)
             ON CONFLICT (routine_id, date) DO UPDATE SET value = excluded.value, ticked_at = excluded.ticked_at",
        ).bind(id).bind(day).bind(value).bind(now()).execute(&mut *tx).await?;
    }
    let ticks: BTreeMap<_, _> = sqlx::query_as::<_, DayTick>(
        "SELECT date, value, ticked_at FROM routine_ticks WHERE routine_id = ?",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .map(|tick| (tick.date, tick))
    .collect();
    let calendar = Calendar {
        schedule: routine.schedule,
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

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

    #[tokio::test]
    async fn environment_appearance_is_validated_and_nullable() {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        crate::db::migrate(&pool).await.unwrap();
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
        let id = created["id"].as_i64().unwrap();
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
            let error = update(&pool, kind, id, json!({ (field): value }))
                .await
                .unwrap_err();
            assert_eq!(error.0, StatusCode::BAD_REQUEST);
            assert!(error.1.contains(field));
        }

        let renamed = update(&pool, kind, id, json!({ "name": "Renamed" }))
            .await
            .unwrap();
        assert_eq!(renamed["icon"], "Invented42");
        assert_eq!(renamed["color"], "amber");
        let cleared = update(&pool, kind, id, json!({ "icon": null, "color": null }))
            .await
            .unwrap();
        assert_eq!(
            cleared,
            json!({ "id": id, "name": "Renamed", "icon": null, "color": null })
        );
    }

    #[tokio::test]
    async fn pinning_a_backlog_task_makes_it_todo_and_only_backlog_items_are_listed() {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        crate::db::migrate(&pool).await.unwrap();
        let status = |item: &Value| item["status"].as_str().unwrap().to_owned();
        let task = create(&pool, Kind::Task, json!({ "name": "Task" }))
            .await
            .unwrap();
        assert_eq!(status(&task), "backlog");
        let id = task["id"].as_i64().unwrap();
        let backlog = async || {
            let mut conn = pool.acquire().await.unwrap();
            backlog_members(&mut conn).await.unwrap().len()
        };
        assert_eq!(backlog().await, 1);

        let pinned = update(&pool, Kind::Task, id, json!({ "pinned": true }))
            .await
            .unwrap();
        assert_eq!(status(&pinned), "todo");
        assert_eq!(backlog().await, 0, "todo tasks leave the backlog");
        // Unpinning keeps the status; pinning a task past backlog keeps its status too.
        let unpinned = update(&pool, Kind::Task, id, json!({ "pinned": false }))
            .await
            .unwrap();
        assert_eq!(status(&unpinned), "todo");
        update(&pool, Kind::Task, id, json!({ "status": "in_progress" }))
            .await
            .unwrap();
        let repinned = update(&pool, Kind::Task, id, json!({ "pinned": true }))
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
        let project = create(
            &pool,
            Kind::Project,
            json!({ "name": "Project", "pinned": true }),
        )
        .await
        .unwrap();
        assert_eq!(
            status(&project),
            "backlog",
            "the Board pin rule is for tasks"
        );
        assert_eq!(backlog().await, 1);
    }

    #[tokio::test]
    async fn delete_guards_goals_and_projects_with_children() {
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
        for sql in [
            "INSERT INTO goals (id, name) VALUES (1, 'Goal')",
            "INSERT INTO projects (id, name, parent_goal_id) VALUES (2, 'Project', 1)",
            "INSERT INTO tasks (id, name, parent_goal_id) VALUES (3, 'Task A', 1), (4, 'Task B', 1)",
            "INSERT INTO routines (id, name, parent_project_id) VALUES (5, 'Routine', 2)",
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }

        for (kind, id, message) in [
            (
                Kind::Goal,
                1,
                "goal 1 has 1 project, 2 tasks; move or delete them first",
            ),
            (
                Kind::Project,
                2,
                "project 2 has 1 routine; move or delete them first",
            ),
        ] {
            let error = delete(&pool, kind, id).await.unwrap_err();
            assert_eq!(error.0, StatusCode::CONFLICT);
            assert_eq!(error.1, message);
        }

        for (kind, id) in [
            (Kind::Routine, 5),
            (Kind::Project, 2),
            (Kind::Task, 3),
            (Kind::Task, 4),
            (Kind::Goal, 1),
        ] {
            assert_eq!(
                delete(&pool, kind, id).await.unwrap(),
                BTreeMap::from([(kind.table(), 1)])
            );
        }
    }
}
