use chrono::{NaiveDate, NaiveTime, SecondsFormat, Utc};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::{QueryBuilder, Sqlite, SqliteConnection, SqlitePool};

use crate::{
    db::{BacklogMember, Error, Kind, ParentRef, Result, Routine, backlog_members, entity, exists},
    logic::{Calendar, DayTick, local_date, today},
};

const ACTIVE_STATUSES: &[&str] = &[
    "todo",
    "in_progress",
    "paused",
    "blocked",
    "done",
    "cancelled",
];
const GOAL_STATUSES: &[&str] = &[
    "draft",
    "formalized",
    "in_progress",
    "paused",
    "blocked",
    "done",
    "cancelled",
];
const PROJECT_STATUSES: &[&str] = &[
    "draft",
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

#[derive(Clone, Copy)]
enum Input {
    Text,
    Choice(&'static [&'static str]),
    Flag,
    Integer,
    Positive,
    Date,
    Time,
    Parent,
    Weekdays,
    EnvironmentIds,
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
            required("parent", Parent),
            field("status", Choice(PROJECT_STATUSES)),
        ],
        Kind::Task => {
            let mut fields = vec![
                nullable("parent", Parent),
                nullable("deadline", Date),
                field("status", Choice(ACTIVE_STATUSES)),
            ];
            if creating {
                fields.push(nullable("backlog_list_id", Integer));
            }
            fields
        }
        Kind::Step => vec![
            required("text", Text),
            field("status", Choice(STEP_STATUSES)),
            nullable("due", Date),
            field("environment_ids", EnvironmentIds),
            field("pinned", Flag),
        ],
        Kind::Routine => vec![
            required("parent", Parent),
            field("status", Choice(ROUTINE_STATUSES)),
            field("weekdays", Weekdays),
            field("every_n_weeks", Positive),
            field("anchor_date", Date),
            nullable("time", Time),
        ],
        Kind::Environment => vec![required("name", Text), required("emoji", Text)],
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
        let schema = match field.input {
            Text => json!({ "type": "string" }),
            Choice(options) => json!({ "type": "string", "enum": options }),
            Flag => json!({ "type": "boolean" }),
            Integer => json!({ "type": "integer" }),
            Positive => json!({ "type": "integer", "minimum": 1 }),
            Date => json!({ "type": "string", "format": "date" }),
            Time => json!({ "type": "string", "pattern": "^([01][0-9]|2[0-3]):[0-5][0-9]$" }),
            Parent => object_schema(
                json!({
                    "kind": { "enum": ["goal", "project"] }, "id": { "type": "integer" },
                }),
                &["kind", "id"],
            ),
            EnvironmentIds => json!({ "type": "array", "items": { "type": "integer" } }),
            Weekdays => {
                json!({ "type": "array", "items": { "type": "integer", "minimum": 1, "maximum": 7 } })
            }
        };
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

pub fn date(value: &str) -> Result<NaiveDate> {
    let date = NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .map_err(|_| Error::invalid("Expected a date in YYYY-MM-DD format"))?;
    if value.len() != 10 || date.to_string() != value {
        return Err(Error::invalid("Expected a date in YYYY-MM-DD format"));
    }
    Ok(date)
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn decode<T: serde::de::DeserializeOwned>(value: Value) -> Result<T> {
    serde_json::from_value(value).map_err(|error| Error::invalid(error.to_string()))
}

async fn validate_parent(
    conn: &mut SqliteConnection,
    parent: ParentRef,
    project: Option<i64>,
) -> Result<()> {
    if !matches!(parent.kind, Kind::Goal | Kind::Project) {
        return Err(Error::invalid("Parent must be a goal or project"));
    }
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

async fn columns(
    conn: &mut SqliteConnection,
    kind: Kind,
    id: Option<i64>,
    data: Value,
    timestamp: &str,
) -> Result<(Columns, Option<Vec<i64>>)> {
    let mut input: Map<String, Value> = decode(data)?;
    let fields = fields(kind, id.is_none());
    if let Some(name) = input
        .keys()
        .find(|name| !fields.iter().any(|field| field.name == *name))
    {
        return Err(Error::invalid(format!("Unknown field {name}")));
    }
    let mut columns = Vec::new();
    let mut environment_ids = None;
    for field in fields {
        let name = field.name;
        let Some(mut value) = input.remove(name) else {
            if field.required {
                return Err(Error::invalid(format!("Missing {name}")));
            }
            continue;
        };
        let invalid = || Error::invalid(format!("Invalid {name}"));
        if matches!(field.input, Input::Parent) {
            let parent: Option<ParentRef> = decode(value)?;
            if let Some(parent) = parent {
                validate_parent(conn, parent, id.filter(|_| kind == Kind::Project)).await?;
            } else if !field.nullable {
                return Err(invalid());
            }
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
                Input::Text if value.is_string() => {}
                Input::Choice(options) if value.as_str().is_some_and(|s| options.contains(&s)) => {}
                Input::Flag if value.is_boolean() => {}
                Input::Integer if value.is_i64() => {}
                Input::Positive if value.as_i64().is_some_and(|n| n >= 1) => {}
                Input::Date => {
                    date(value.as_str().ok_or_else(invalid)?)?;
                }
                Input::Time => {
                    let s = value.as_str().ok_or_else(invalid)?;
                    let time = NaiveTime::parse_from_str(s, "%H:%M").map_err(|_| invalid())?;
                    if time.format("%H:%M").to_string() != s {
                        return Err(invalid());
                    }
                }
                Input::EnvironmentIds => {
                    environment_ids = Some(decode(value)?);
                    continue;
                }
                Input::Weekdays => {
                    let days: Vec<u8> = decode(value)?;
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
        if name == "backlog_list_id"
            && let Some(id) = value.as_i64()
        {
            exists(conn, Kind::BacklogList, id).await?;
        }
        if name == "pinned" && id.is_none() && value == true {
            columns.push(("pinned_at", json!(timestamp)));
        }
        columns.push((name, value));
    }
    Ok((columns, environment_ids))
}

async fn replace_step_environments(
    conn: &mut SqliteConnection,
    step_id: i64,
    environment_ids: Vec<i64>,
) -> Result<()> {
    let ids = json!(environment_ids).to_string();
    let unknown: bool = sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1 FROM json_each(?) AS requested
            WHERE NOT EXISTS (SELECT 1 FROM environments WHERE id = requested.value)
        )",
    )
    .bind(&ids)
    .fetch_one(&mut *conn)
    .await?;
    if unknown {
        return Err(Error::missing(Kind::Environment.table()));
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
    let (mut columns, environment_ids) = columns(conn, kind, None, data, &timestamp).await?;
    match kind {
        Kind::Step => {
            let task = owner.expect("a new step needs a task").id;
            exists(conn, Kind::Task, task).await?;
            let position: i64 = sqlx::query_scalar(
                "SELECT coalesce(max(position), -1) + 1 FROM steps WHERE task_id = ?",
            )
            .bind(task)
            .fetch_one(&mut *conn)
            .await?;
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
            let members = backlog_members(conn)
                .await?
                .into_iter()
                .filter(|item| item.list_id == list)
                .collect::<Vec<_>>();
            set_backlog_positions(conn, &members).await?;
            columns.push(("backlog_position", json!(members.len())));
        }
        _ => {}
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
    if let Some(ids) = environment_ids {
        replace_step_environments(conn, id, ids).await?;
    }
    entity(conn, kind, id).await
}

pub async fn update(pool: &SqlitePool, kind: Kind, id: i64, data: Value) -> Result<Value> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    exists(&mut tx, kind, id).await?;
    let timestamp = now();
    let (mut columns, environment_ids) = columns(&mut tx, kind, Some(id), data, &timestamp).await?;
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
    if let Some(ids) = environment_ids {
        replace_step_environments(&mut tx, id, ids).await?;
    }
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

pub async fn add_comment(pool: &SqlitePool, kind: Kind, id: i64, data: Value) -> Result<Value> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let item = insert(&mut tx, Kind::Comment, data, Some(ParentRef { kind, id })).await?;
    tx.commit().await?;
    Ok(item)
}

pub async fn delete(pool: &SqlitePool, kind: Kind, id: i64) -> Result<()> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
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
    let sql = format!("DELETE FROM {} WHERE id = ?", kind.table());
    if sqlx::query(&sql)
        .bind(id)
        .execute(&mut *tx)
        .await?
        .rows_affected()
        == 0
    {
        return Err(Error::missing(kind.table()));
    }
    tx.commit().await?;
    Ok(())
}

pub async fn reorder_steps(pool: &SqlitePool, task_id: i64, ids: Vec<i64>) -> Result<()> {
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

#[derive(Deserialize)]
pub struct Move {
    kind: Kind,
    id: i64,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    list_id: Option<i64>,
    index: i64,
}

pub async fn move_backlog(pool: &SqlitePool, movement: Move) -> Result<()> {
    let Move {
        kind,
        id,
        list_id,
        index,
    } = movement;
    if !matches!(kind, Kind::Task | Kind::Project) {
        return Err(Error::invalid("Only projects and tasks can be moved"));
    }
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
            "Only open projects and tasks belong to the backlog",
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

pub async fn tick(
    pool: &SqlitePool,
    id: i64,
    day: NaiveDate,
    value: Option<&str>,
) -> Result<DayTick> {
    let today = today();
    if let Some(value) = value {
        if day > today {
            return Err(Error::invalid("Cannot tick a future date"));
        }
        if !matches!(value, "check" | "failed" | "skipped") {
            return Err(Error::invalid("Invalid tick value"));
        }
    }
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let routine: Routine = sqlx::query_as("SELECT * FROM routines WHERE id = ?")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| Error::missing("Routine"))?;
    let tick = if let Some(value) = value {
        sqlx::query_as(
            "INSERT INTO routine_ticks (routine_id, date, value, manual, ticked_at) VALUES (?, ?, ?, ?, ?)
             ON CONFLICT (routine_id, date) DO UPDATE SET value = excluded.value, manual = excluded.manual, ticked_at = excluded.ticked_at
             RETURNING date, value, manual, ticked_at",
        ).bind(id).bind(day).bind(value).bind(day < today).bind(now()).fetch_one(&mut *tx).await?
    } else {
        sqlx::query("DELETE FROM routine_ticks WHERE routine_id = ? AND date = ?")
            .bind(id)
            .bind(day)
            .execute(&mut *tx)
            .await?;
        Calendar {
            schedule: routine.schedule,
            building: routine.item.status == "building",
            created: local_date(&routine.item.created_at),
            today,
            ticks: None,
        }
        .day(day)
    };
    tx.commit().await?;
    Ok(tick)
}
