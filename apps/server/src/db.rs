use std::{
    collections::{BTreeMap, HashMap},
    ops::Deref,
    sync::LazyLock,
};

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::migrate::{Migrate, MigrateError, Migrator};
use sqlx::{Connection, FromRow, SqliteConnection, SqlitePool};
use uuid::{NoContext, Timestamp, Uuid};

use crate::logic::{Calendar, DayTick, Progress, Schedule, today};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub struct Error(pub StatusCode, pub String);

impl Error {
    pub fn invalid(message: impl Into<String>) -> Self {
        Self(StatusCode::BAD_REQUEST, message.into())
    }

    pub fn missing(item: &str) -> Self {
        Self(StatusCode::NOT_FOUND, format!("{item} not found"))
    }

    pub fn required(field: &str) -> Self {
        Self::invalid(format!("{field} is required"))
    }

    pub fn expected(field: &str, expected: &str) -> Self {
        Self::invalid(format!("{field} must be {expected}"))
    }

    pub fn choice(field: &str, value: &str, context: &str, allowed: &[&str]) -> Self {
        Self::invalid(format!(
            "Invalid {field} '{value}'{context}; allowed: {}",
            allowed.join(", ")
        ))
    }
}

impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        eprintln!("{error}");
        Self(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Database operation failed".into(),
        )
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

/// What a row is. The three ticket kinds share the `tickets` table, where this is `type`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(rename_all = "snake_case")]
pub enum Kind {
    Goal,
    Task,
    Routine,
    Step,
    Environment,
    BacklogList,
    Comment,
}

/// The kinds stored in `tickets`, in the order the API lists them.
pub const TICKETS: &[Kind] = &[Kind::Goal, Kind::Task, Kind::Routine];

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Goal => "goal",
            Self::Task => "task",
            Self::Routine => "routine",
            Self::Step => "step",
            Self::Environment => "environment",
            Self::BacklogList => "backlog_list",
            Self::Comment => "comment",
        }
    }

    pub fn is_ticket(self) -> bool {
        TICKETS.contains(&self)
    }

    pub fn missing(self, id: &str) -> Error {
        Error::missing(&format!("{} {id}", self.name().replace('_', " ")))
    }

    pub fn parse(value: &str, context: &str, allowed: &[Self]) -> Result<Self> {
        allowed
            .iter()
            .copied()
            .find(|kind| kind.name() == value)
            .ok_or_else(|| {
                let names = allowed.iter().map(|kind| kind.name()).collect::<Vec<_>>();
                Error::choice("kind", value, context, &names)
            })
    }

    pub fn table(self) -> &'static str {
        match self {
            Self::Goal | Self::Task | Self::Routine => "tickets",
            Self::Step => "steps",
            Self::Environment => "environments",
            Self::BacklogList => "backlog_lists",
            Self::Comment => "ticket_comments",
        }
    }
}

/// A new primary key: a UUIDv7 as lowercase text. One process's ids sort in creation order.
pub fn new_id() -> String {
    Uuid::now_v7().to_string()
}

/// A ticket's key, such as `LIFE-3`, built in SQL from the realm prefix and `number` of table
/// alias `t`. Numbers are unique within a realm (`key_sequences`).
pub fn key_sql(t: &str) -> String {
    format!("((SELECT prefix FROM realms WHERE id = {t}.realm_id) || '-' || {t}.number)")
}

/// The type prefixes of keys before realms. They can never be a realm prefix, so an old key
/// such as `T-31` always fails.
pub const RETIRED_TYPE_PREFIXES: &[&str] = &["G", "T", "R", "P"];

/// Whether `prefix` has the shape of a realm prefix: 1 to 10 letters A to Z.
pub fn prefix_shape(prefix: &str) -> bool {
    (1..=10).contains(&prefix.len()) && prefix.bytes().all(|b| b.is_ascii_uppercase())
}

/// The uppercase prefix and the number of a key such as `life-31`: 1 to 10 ASCII letters, `-`,
/// then a positive decimal number without leading zeros. The prefix is not checked here.
pub fn parse_key(text: &str) -> Option<(String, i64)> {
    let (prefix, digits) = text.split_once('-')?;
    let prefix = prefix.to_ascii_uppercase();
    let valid = prefix_shape(&prefix)
        && !digits.starts_with('0')
        && !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit());
    Some((prefix, digits.parse().ok().filter(|_| valid)?))
}

/// A realm id by prefix (any case), or 404.
pub async fn realm_id(conn: &mut SqliteConnection, prefix: &str) -> Result<String> {
    let prefix = prefix.trim().to_ascii_uppercase();
    sqlx::query_scalar("SELECT id FROM realms WHERE prefix = ?")
        .bind(&prefix)
        .fetch_optional(conn)
        .await?
        .ok_or_else(|| Error::missing(&format!("realm {prefix}")))
}

/// The realm id of an optional prefix filter; None means every realm.
pub async fn realm_filter(
    conn: &mut SqliteConnection,
    prefix: Option<&str>,
) -> Result<Option<String>> {
    match prefix.map(str::trim).filter(|p| !p.is_empty()) {
        Some(prefix) => realm_id(conn, prefix).await.map(Some),
        None => Ok(None),
    }
}

/// A ticket inside the server: its kind and UUID. The API names it by key instead.
#[derive(Clone, Debug)]
pub struct TicketRef {
    pub kind: Kind,
    pub id: String,
    /// The key it was found by, when it was: a write re-checks it in its own transaction
    /// (see `recheck`), since a realm move may give the ticket a new key in between.
    pub key: Option<String>,
}

impl TicketRef {
    pub fn new(kind: Kind, id: impl Into<String>) -> Self {
        Self {
            kind,
            id: id.into(),
            key: None,
        }
    }
}

impl PartialEq for TicketRef {
    fn eq(&self, other: &Self) -> bool {
        (self.kind, &self.id) == (other.kind, &other.id)
    }
}

impl Eq for TicketRef {}

impl std::hash::Hash for TicketRef {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        (self.kind, &self.id).hash(state)
    }
}

/// Checks, inside a write's transaction, that the key `ticket` was found by still names it.
/// Keys are resolved before the transaction starts, so a realm move or prefix change can
/// commit in between; the old key then finds nothing and the write is refused with 404,
/// rather than landing on the moved ticket under its new key.
pub async fn recheck(conn: &mut SqliteConnection, ticket: &TicketRef) -> Result<()> {
    let Some(key) = &ticket.key else {
        return Ok(());
    };
    match find_key(conn, key).await {
        Ok(found) if found.id == ticket.id => Ok(()),
        Ok(_) => Err(Error::missing(key)),
        Err(error) if error.0 == StatusCode::BAD_REQUEST => Err(Error::missing(key)),
        Err(error) => Err(error),
    }
}

/// The ticket a key such as `life-3` names: its realm prefix (any case) and number together.
/// A malformed key, an old type prefix (G, T, R, P) or a prefix no realm has now is a 400; a
/// realm's unused number is a 404.
pub async fn find_key(conn: &mut SqliteConnection, key: &str) -> Result<TicketRef> {
    let key = key.trim();
    let (prefix, number) = parse_key(key).ok_or_else(|| {
        Error::invalid(format!(
            "Invalid key '{key}'; expected a realm prefix and a number such as LIFE-12"
        ))
    })?;
    if RETIRED_TYPE_PREFIXES.contains(&prefix.as_str()) {
        return Err(Error::invalid(format!(
            "Invalid key '{key}': keys start with a realm prefix such as LIFE-{number}; G-, T-, R- and P- keys are retired"
        )));
    }
    let found = sqlx::query_as::<_, (Kind, String)>(
        "SELECT t.type, t.id FROM tickets t JOIN realms r ON r.id = t.realm_id
         WHERE r.prefix = ? AND t.number = ?",
    )
    .bind(&prefix)
    .bind(number)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some((kind, id)) = found {
        let key = Some(format!("{prefix}-{number}"));
        return Ok(TicketRef { kind, id, key });
    }
    let realm: Option<i64> = sqlx::query_scalar("SELECT 1 FROM realms WHERE prefix = ?")
        .bind(&prefix)
        .fetch_optional(conn)
        .await?;
    Err(match realm {
        Some(_) => Error::missing(&format!("{prefix}-{number}")),
        None => Error::invalid(format!(
            "Invalid key '{key}': no realm has the prefix {prefix}"
        )),
    })
}

/// The ticket `key` names, if its type (not its prefix) is one of `allowed`. `what` names the
/// tool or field in the error.
pub async fn resolve(
    conn: &mut SqliteConnection,
    key: &str,
    what: &str,
    allowed: &[Kind],
) -> Result<TicketRef> {
    let ticket = find_key(conn, key).await?;
    if !allowed.contains(&ticket.kind) {
        let names = allowed.iter().map(|kind| kind.name()).collect::<Vec<_>>();
        let article = |name: &str| {
            if name.starts_with(['a', 'e', 'i', 'o', 'u']) {
                "an"
            } else {
                "a"
            }
        };
        return Err(Error::invalid(format!(
            "{} is {} {}, but {what} needs {} {}",
            key.trim().to_uppercase(),
            article(ticket.kind.name()),
            ticket.kind.name(),
            article(names[0]),
            names.join(" or ")
        )));
    }
    Ok(ticket)
}

#[derive(FromRow, Serialize)]
pub struct Pin {
    pub pinned: bool,
    pub pinned_at: Option<String>,
}

/// A ticket's parent: its UUID, and its kind and key for the API.
#[derive(FromRow)]
pub struct Parent {
    pub parent_id: Option<String>,
    parent_kind: Option<Kind>,
    parent_key: Option<String>,
}

impl Parent {
    pub fn get(&self) -> Option<TicketRef> {
        Some(TicketRef::new(self.parent_kind?, self.parent_id.clone()?))
    }
}

impl Serialize for Parent {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        match (self.parent_kind, &self.parent_key) {
            (Some(kind), Some(key)) => json!({ "kind": kind, "key": key }).serialize(s),
            _ => s.serialize_none(),
        }
    }
}

/// A goal, task or routine. The API never shows its UUID.
#[derive(FromRow, Serialize)]
pub struct Ticket {
    #[serde(skip)]
    pub id: String,
    pub kind: Kind,
    pub key: String,
    /// The realm's prefix; `realm_id` is its UUID.
    pub realm: String,
    #[serde(skip)]
    pub realm_id: String,
    pub name: String,
    pub description: String,
    pub status: String,
    #[sqlx(flatten)]
    pub parent: Parent,
    pub position: i64,
    pub deadline: Option<NaiveDate>,
    #[sqlx(json)]
    pub labels: Vec<String>,
    #[sqlx(json)]
    pub spaces: Vec<String>,
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub pin: Pin,
    pub created_at: String,
    pub updated_at: String,
}

impl Ticket {
    pub fn reference(&self) -> TicketRef {
        TicketRef::new(self.kind, &self.id)
    }
}

/// A routine: a ticket with a schedule (`routine_schedules`).
#[derive(Serialize)]
pub struct Routine {
    #[serde(flatten)]
    pub ticket: Ticket,
    #[serde(flatten)]
    pub schedule: Schedule,
    pub time: Option<String>,
}

impl Deref for Routine {
    type Target = Ticket;

    fn deref(&self) -> &Ticket {
        &self.ticket
    }
}

#[derive(FromRow)]
struct TicketRow {
    #[sqlx(flatten)]
    ticket: Ticket,
    weekdays: Option<i64>,
    every_n_weeks: Option<i64>,
    anchor_date: Option<NaiveDate>,
    time: Option<String>,
}

impl TicketRow {
    fn routine(self) -> Routine {
        Routine {
            schedule: Schedule {
                weekdays: self.weekdays.unwrap_or(127),
                every_n_weeks: self.every_n_weeks.unwrap_or(1),
                anchor_date: self.anchor_date.unwrap_or_else(today),
            },
            time: self.time,
            ticket: self.ticket,
        }
    }

    fn json(self) -> Value {
        if self.ticket.kind == Kind::Routine {
            json!(self.routine())
        } else {
            json!(self.ticket)
        }
    }
}

/// Every ticket column, with its key, parent, own labels and spaces (names, case-insensitive
/// order) and, for routines, the schedule. Filter on `t`.
static TICKET_SELECT: LazyLock<String> = LazyLock::new(|| {
    let names = |tags: &str, tag: &str| {
        format!(
            "(SELECT json_group_array({tags}.name ORDER BY {tags}.name)
              FROM ticket_{tags} JOIN {tags} ON {tags}.id = ticket_{tags}.{tag}_id
              WHERE ticket_{tags}.ticket_id = t.id)"
        )
    };
    format!(
        "SELECT t.id, t.type AS kind, t.number, {} AS key, t.realm_id,
             (SELECT prefix FROM realms WHERE id = t.realm_id) AS realm, t.name, t.description, t.status,
             t.parent_id, p.type AS parent_kind, {} AS parent_key, t.position, t.deadline,
             t.pinned, t.pinned_at, t.created_at, t.updated_at, {} AS labels, {} AS spaces,
             s.weekdays, s.every_n_weeks, s.anchor_date, s.time
         FROM tickets t LEFT JOIN tickets p ON p.id = t.parent_id
         LEFT JOIN routine_schedules s ON s.ticket_id = t.id",
        key_sql("t"),
        key_sql("p"),
        names("labels", "label"),
        names("spaces", "space")
    )
});

#[derive(FromRow, Serialize)]
pub struct Step {
    pub id: String,
    #[serde(skip)]
    pub ticket_id: String,
    pub task_key: String,
    pub text: String,
    pub status: String,
    pub due: Option<NaiveDate>,
    #[sqlx(json)]
    pub environment_ids: Vec<String>,
    position: i64,
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub pin: Pin,
    created_at: String,
    pub updated_at: String,
}

static STEP_SELECT: LazyLock<String> = LazyLock::new(|| {
    format!(
        "SELECT steps.*, (SELECT {} FROM tickets t WHERE t.id = steps.ticket_id) AS task_key, (
             SELECT json_group_array(environment_id ORDER BY environment_id)
             FROM step_environments WHERE step_id = steps.id
         ) AS environment_ids FROM steps",
        key_sql("t")
    )
});

#[derive(FromRow, Serialize)]
pub struct Environment {
    pub id: String,
    pub name: String,
    icon: Option<String>,
    color: Option<String>,
}

#[derive(FromRow, Serialize)]
pub struct BacklogList {
    pub id: String,
    name: String,
    position: i64,
    /// The realm's prefix.
    realm: String,
}

/// Every backlog list column, with the realm's prefix as `realm`. Filter on `l`.
pub const BACKLOG_LIST_SELECT: &str = "SELECT l.id, l.name, l.position,
    (SELECT prefix FROM realms WHERE id = l.realm_id) AS realm FROM backlog_lists l";

#[derive(FromRow, Serialize)]
pub struct Comment {
    id: String,
    body: String,
    created_at: String,
    updated_at: String,
}

async fn prepare_ticket_ids(conn: &mut SqliteConnection) -> std::result::Result<(), sqlx::Error> {
    let mut tx = conn.begin().await?;
    // The map stays on this connection, which also runs 0011 and drops it on success.
    sqlx::query(
        "CREATE TEMP TABLE id_map (
    tbl TEXT NOT NULL,
    old_id INTEGER NOT NULL,
    id TEXT NOT NULL UNIQUE,
    PRIMARY KEY (tbl, old_id)
)",
    )
    .execute(&mut *tx)
    .await?;

    // Keep SQLite's timestamp parsing and second-level precision. Ticks have no old id,
    // so use rowid for the join and order by (ticked_at, routine_id, date).
    let rows = sqlx::query_as::<_, (String, i64, Option<i64>)>(
        "SELECT tbl, old_id, ms FROM (
SELECT 'goal' AS tbl, id AS old_id, id AS ord, unixepoch(created_at) * 1000 AS ms FROM goals
UNION ALL SELECT 'project', id, id, unixepoch(created_at) * 1000 FROM projects
UNION ALL SELECT 'task', id, id, unixepoch(created_at) * 1000 FROM tasks
UNION ALL SELECT 'routine', id, id, unixepoch(created_at) * 1000 FROM routines
UNION ALL SELECT 'step', id, id, unixepoch(created_at) * 1000 FROM steps
UNION ALL SELECT 'comment', id, id, unixepoch(created_at) * 1000 FROM comments
UNION ALL SELECT 'link', id, id, unixepoch(created_at) * 1000 FROM links
UNION ALL SELECT 'backlog_list', id, id, unixepoch(created_at) * 1000 FROM backlog_lists
UNION ALL SELECT 'environment', id, id, unixepoch() * 1000 FROM environments
UNION ALL SELECT 'label', id, id, unixepoch() * 1000 FROM labels
UNION ALL SELECT 'space', id, id, unixepoch() * 1000 FROM spaces
UNION ALL SELECT 'tick', rowid, row_number() OVER (ORDER BY ticked_at, routine_id, date), unixepoch(ticked_at) * 1000 FROM routine_ticks
         ) ORDER BY tbl, ord",
    )
    .fetch_all(&mut *tx)
    .await?;

    let mut previous_table = String::new();
    let mut previous_ms = None;
    for (table, old_id, created_ms) in rows {
        if table != previous_table {
            previous_ms = None;
        }
        // The smallest strictly increasing sequence at or after the source timestamps.
        let ms = match (previous_ms, created_ms) {
            (Some(previous), Some(created)) => created.max(previous + 1),
            (Some(previous), None) => previous + 1,
            (None, Some(created)) => created,
            (None, None) => {
                return Err(sqlx::Error::Protocol(format!(
                    "0011 cannot read the timestamp for {table} {old_id}"
                )));
            }
        };
        if !(0..1 << 48).contains(&ms) {
            return Err(sqlx::Error::Protocol(format!(
                "0011 timestamp out of range for {table} {old_id}"
            )));
        }
        previous_ms = Some(ms);
        let ms = ms as u64;
        let timestamp = Timestamp::from_unix(NoContext, ms / 1000, (ms % 1000) as u32 * 1_000_000);
        sqlx::query("INSERT INTO temp.id_map (tbl, old_id, id) VALUES (?, ?, ?)")
            .bind(&table)
            .bind(old_id)
            .bind(Uuid::new_v7(timestamp).to_string())
            .execute(&mut *tx)
            .await?;
        previous_table = table;
    }
    // Mark a prepared map even when the source database is empty.
    sqlx::query("INSERT INTO temp.id_map VALUES ('', 0, '')")
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}

/// Life's id for 0013, which creates the realm. The table stays on this connection; 0013 drops it.
async fn prepare_default_realm(
    conn: &mut SqliteConnection,
) -> std::result::Result<(), sqlx::Error> {
    sqlx::query("CREATE TEMP TABLE realm_seed (id TEXT NOT NULL)")
        .execute(&mut *conn)
        .await?;
    sqlx::query("INSERT INTO temp.realm_seed (id) VALUES (?)")
        .bind(new_id())
        .execute(conn)
        .await?;
    Ok(())
}

async fn run_migrations(
    pool: &SqlitePool,
    migrator: &Migrator,
) -> std::result::Result<(), MigrateError> {
    let mut conn = pool.acquire().await?;
    // SQLite ignores changes to foreign_keys inside the migrator's transactions.
    sqlx::query("PRAGMA foreign_keys = OFF")
        .execute(&mut *conn)
        .await?;
    let result = async {
        // Migrations that need ids from Rust: run everything before them, then prepare the ids.
        for version in [11, 13] {
            if !migrator.version_exists(version) {
                continue;
            }
            conn.ensure_migrations_table().await?;
            let applied = conn.list_applied_migrations().await?;
            if applied.iter().any(|migration| migration.version == version) {
                continue;
            }
            let before = Migrator {
                migrations: migrator
                    .iter()
                    .filter(|m| m.version < version)
                    .cloned()
                    .collect(),
                ..Migrator::DEFAULT
            };
            before.run(&mut *conn).await?;
            match version {
                11 => prepare_ticket_ids(&mut conn).await?,
                _ => prepare_default_realm(&mut conn).await?,
            }
        }
        migrator.run(&mut *conn).await
    }
    .await;
    sqlx::query("DROP TABLE IF EXISTS temp.id_map")
        .execute(&mut *conn)
        .await?;
    sqlx::query("DROP TABLE IF EXISTS temp.realm_seed")
        .execute(&mut *conn)
        .await?;
    sqlx::query("PRAGMA foreign_keys = ON")
        .execute(&mut *conn)
        .await?;
    result
}

pub async fn migrate(pool: &SqlitePool) -> std::result::Result<(), MigrateError> {
    run_migrations(pool, &sqlx::migrate!()).await
}

pub async fn exists(conn: &mut SqliteConnection, kind: Kind, id: &str) -> Result<()> {
    let found = if kind.is_ticket() {
        sqlx::query_scalar::<_, i64>("SELECT 1 FROM tickets WHERE id = ? AND type = ?")
            .bind(id)
            .bind(kind)
            .fetch_optional(conn)
            .await?
    } else {
        sqlx::query_scalar::<_, i64>(&format!("SELECT 1 FROM {} WHERE id = ?", kind.table()))
            .bind(id)
            .fetch_optional(conn)
            .await?
    };
    found.map(|_| ()).ok_or_else(|| kind.missing(id))
}

pub async fn entity(conn: &mut SqliteConnection, kind: Kind, id: &str) -> Result<Value> {
    if kind.is_ticket() {
        let sql = format!("{} WHERE t.id = ? AND t.type = ?", *TICKET_SELECT);
        let row = sqlx::query_as::<_, TicketRow>(&sql)
            .bind(id)
            .bind(kind)
            .fetch_optional(conn)
            .await?
            .ok_or_else(|| kind.missing(id))?;
        return Ok(row.json());
    }
    let sql = match kind {
        Kind::Step => format!("{} WHERE id = ?", *STEP_SELECT),
        Kind::BacklogList => format!("{BACKLOG_LIST_SELECT} WHERE l.id = ?"),
        _ => format!("SELECT * FROM {} WHERE id = ?", kind.table()),
    };
    macro_rules! read {
        ($ty:ty) => {{
            let row = sqlx::query_as::<_, $ty>(&sql)
                .bind(id)
                .fetch_optional(conn)
                .await?
                .ok_or_else(|| kind.missing(id))?;
            json!(row)
        }};
    }
    Ok(match kind {
        Kind::Step => read!(Step),
        Kind::Environment => read!(Environment),
        Kind::BacklogList => read!(BacklogList),
        Kind::Comment => read!(Comment),
        _ => unreachable!("tickets are read above"),
    })
}

pub async fn environments(pool: &SqlitePool) -> Result<Vec<Environment>> {
    environments_in(&mut *pool.acquire().await?).await
}

pub async fn environments_in(conn: &mut SqliteConnection) -> Result<Vec<Environment>> {
    Ok(sqlx::query_as("SELECT * FROM environments ORDER BY id")
        .fetch_all(conn)
        .await?)
}

pub async fn comments(pool: &SqlitePool, ticket: &TicketRef) -> Result<Vec<Comment>> {
    Ok(sqlx::query_as(
        "SELECT * FROM ticket_comments WHERE ticket_id = ? ORDER BY created_at DESC, id DESC",
    )
    .bind(&ticket.id)
    .fetch_all(pool)
    .await?)
}

pub fn open(status: &str) -> bool {
    !matches!(status, "done" | "cancelled")
}

pub struct BacklogMember {
    pub kind: Kind,
    pub id: String,
    pub realm_id: String,
    pub list_id: Option<String>,
    pub nested: bool,
}

/// Tasks in backlog status, in display order. Without a `backlog_entries` row a ticket is in the
/// general backlog and sorts last. `nested` marks a task whose parent task is in backlog too: the
/// Backlog shows only the parent's row, but the child keeps its list and position.
pub async fn backlog_members(conn: &mut SqliteConnection) -> Result<Vec<BacklogMember>> {
    let rows = sqlx::query_as::<_, (Kind, String, String, Option<String>, bool)>(
        "SELECT t.type, t.id, t.realm_id, e.list_id, EXISTS (
             SELECT 1 FROM tickets p WHERE p.id = t.parent_id AND p.type = 'task' AND p.status = 'backlog'
         ) FROM tickets t
         LEFT JOIN backlog_entries e ON e.ticket_id = t.id
         WHERE t.type = 'task' AND t.status = 'backlog'
         ORDER BY e.position ASC NULLS LAST, t.created_at, t.id",
    )
    .fetch_all(conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(kind, id, realm_id, list_id, nested)| BacklogMember {
            kind,
            id,
            realm_id,
            list_id,
            nested,
        })
        .collect())
}

// shortcut: page reads use a snapshot of the small prototype database; narrow the queries if it grows.
/// Every ticket by kind, keyed by UUID, so maps iterate in creation order.
pub struct Data {
    pub today: NaiveDate,
    pub goals: BTreeMap<String, Ticket>,
    pub tasks: BTreeMap<String, Ticket>,
    pub routines: BTreeMap<String, Routine>,
    pub steps: HashMap<String, Vec<Step>>,
    pub ticks: HashMap<String, BTreeMap<NaiveDate, DayTick>>,
    pub comment_counts: HashMap<String, usize>,
    /// Every goal's and task's roll-up, by UUID.
    pub rollups: HashMap<String, Rollup>,
}

/// What a goal or task adds up to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rollup {
    /// Its own steps plus a unit for each child goal or task that isn't cancelled: a done child
    /// counts as complete, an empty child as one open unit, and any other child as its own
    /// roll-up. Routines never count.
    pub progress: Progress,
    /// Open pinned steps of the ticket and everything under it.
    pub pinned_steps: usize,
}

struct Rollups<'a> {
    children: HashMap<&'a str, Vec<&'a Ticket>>,
    steps: &'a HashMap<String, Vec<Step>>,
    memo: HashMap<String, Rollup>,
}

impl Rollups<'_> {
    fn get(&mut self, ticket: &Ticket) -> Rollup {
        if let Some(rollup) = self.memo.get(&ticket.id) {
            return *rollup;
        }
        // The server refuses cycles; this only guards against raw SQL.
        self.memo.insert(ticket.id.clone(), Rollup::default());
        let mut sum = Rollup::default();
        for step in self.steps.get(&ticket.id).into_iter().flatten() {
            let open = matches!(step.status.as_str(), "todo" | "wip");
            sum.progress.total += 1;
            sum.progress.done += usize::from(!open);
            sum.pinned_steps += usize::from(open && step.pin.pinned);
        }
        for child in self
            .children
            .get(ticket.id.as_str())
            .cloned()
            .unwrap_or_default()
        {
            let rollup = self.get(child);
            sum.pinned_steps += rollup.pinned_steps;
            let unit = match (child.kind, child.status.as_str()) {
                (_, "cancelled") => continue,
                (Kind::Goal, _) => rollup.progress,
                (_, "done") => {
                    let total = rollup.progress.total.max(1);
                    Progress { done: total, total }
                }
                _ if rollup.progress.total == 0 => Progress { done: 0, total: 1 },
                _ => rollup.progress,
            };
            sum.progress.done += unit.done;
            sum.progress.total += unit.total;
        }
        self.memo.insert(ticket.id.clone(), sum);
        sum
    }
}

fn rollups(
    goals: &BTreeMap<String, Ticket>,
    tasks: &BTreeMap<String, Ticket>,
    steps: &HashMap<String, Vec<Step>>,
) -> HashMap<String, Rollup> {
    let mut children = HashMap::<&str, Vec<&Ticket>>::new();
    for ticket in goals.values().chain(tasks.values()) {
        if let Some(parent) = &ticket.parent.parent_id {
            children.entry(parent).or_default().push(ticket);
        }
    }
    let mut rollups = Rollups {
        children,
        steps,
        memo: HashMap::new(),
    };
    for ticket in goals.values().chain(tasks.values()) {
        rollups.get(ticket);
    }
    rollups.memo
}

impl Data {
    pub async fn load(conn: &mut SqliteConnection) -> Result<Self> {
        Self::load_in(conn, None).await
    }

    /// Only the tickets of the realm with UUID `realm`, when given. Trees never cross realms, so
    /// every ancestor and child of a loaded ticket is loaded too.
    pub async fn load_in(conn: &mut SqliteConnection, realm: Option<&str>) -> Result<Self> {
        let (mut goals, mut tasks) = (BTreeMap::new(), BTreeMap::new());
        let mut routines = BTreeMap::new();
        let sql = format!("{} WHERE ?1 IS NULL OR t.realm_id = ?1", *TICKET_SELECT);
        for row in sqlx::query_as::<_, TicketRow>(&sql)
            .bind(realm)
            .fetch_all(&mut *conn)
            .await?
        {
            let id = row.ticket.id.clone();
            let map: &mut BTreeMap<_, _> = match row.ticket.kind {
                Kind::Goal => &mut goals,
                Kind::Task => &mut tasks,
                _ => {
                    routines.insert(id, row.routine());
                    continue;
                }
            };
            map.insert(id, row.ticket);
        }
        let mut steps = HashMap::<_, Vec<Step>>::new();
        for step in sqlx::query_as::<_, Step>(&format!("{} ORDER BY position, id", *STEP_SELECT))
            .fetch_all(&mut *conn)
            .await?
        {
            steps.entry(step.ticket_id.clone()).or_default().push(step);
        }
        let mut ticks = HashMap::<_, BTreeMap<_, _>>::new();
        for row in sqlx::query_as::<_, TickRow>("SELECT * FROM routine_ticks")
            .fetch_all(&mut *conn)
            .await?
        {
            ticks
                .entry(row.ticket_id)
                .or_default()
                .insert(row.day.date, row.day);
        }
        let comment_counts = sqlx::query_as::<_, (String, i64)>(
            "SELECT ticket_id, count(*) FROM ticket_comments GROUP BY ticket_id",
        )
        .fetch_all(conn)
        .await?
        .into_iter()
        .map(|(id, count)| (id, count as usize))
        .collect();
        let rollups = rollups(&goals, &tasks, &steps);
        Ok(Self {
            today: today(),
            goals,
            tasks,
            routines,
            steps,
            ticks,
            comment_counts,
            rollups,
        })
    }

    pub fn get(&self, kind: Kind, id: &str) -> Option<&Ticket> {
        match kind {
            Kind::Goal => self.goals.get(id),
            Kind::Task => self.tasks.get(id),
            Kind::Routine => self.routines.get(id).map(|r| &r.ticket),
            _ => None,
        }
    }

    /// Every ticket, goals first, each kind in creation order.
    pub fn tickets(&self) -> impl Iterator<Item = &Ticket> {
        (self.goals.values())
            .chain(self.tasks.values())
            .chain(self.routines.values().map(|r| &r.ticket))
    }

    pub fn rollup(&self, id: &str) -> Rollup {
        self.rollups.get(id).copied().unwrap_or_default()
    }

    pub fn steps(&self, id: &str) -> &[Step] {
        self.steps.get(id).map_or(&[], Vec::as_slice)
    }

    pub fn calendar(&self, routine: &Routine) -> Calendar<'_> {
        Calendar {
            schedule: routine.schedule,
            today: self.today,
            ticks: self.ticks.get(&routine.id),
        }
    }
}

#[derive(FromRow)]
struct TickRow {
    ticket_id: String,
    #[sqlx(flatten)]
    day: DayTick,
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::{
        Row,
        sqlite::{SqliteConnectOptions, SqlitePoolOptions},
    };

    const TABLES: &[&str] = &[
        "goals",
        "projects",
        "tasks",
        "steps",
        "step_environments",
        "routines",
        "routine_ticks",
        "comments",
        "labels",
        "item_labels",
        "backlog_lists",
    ];

    async fn pool_at(version: i64) -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                SqliteConnectOptions::new()
                    .in_memory(true)
                    .foreign_keys(true),
            )
            .await
            .unwrap();
        migrate_to(&pool, version).await;
        pool
    }

    /// Runs the migrations up to `version`, like `migrate`.
    async fn migrate_to(pool: &SqlitePool, version: i64) {
        let mut migrator = sqlx::migrate!();
        migrator.migrations = migrator
            .migrations
            .iter()
            .filter(|m| m.version <= version)
            .cloned()
            .collect();
        run_migrations(pool, &migrator).await.unwrap();
    }

    async fn run(pool: &SqlitePool, statements: &[&str]) {
        for sql in statements {
            sqlx::query(sql).execute(pool).await.unwrap();
        }
    }

    #[tokio::test]
    async fn environment_icon_migration_backfills_known_names_and_aliases() {
        let pool = pool_at(6).await;
        sqlx::query(
            "INSERT INTO environments (name) VALUES
             ('Something'), (' HOUSE '), ('Desk'), ('CALLS'), ('Outside'), ('Work'),
             ('Shopping'), ('Driving'), ('Garden'), ('Other')",
        )
        .execute(&pool)
        .await
        .unwrap();

        migrate(&pool).await.unwrap();
        let actual: Vec<_> = environments(&pool)
            .await
            .unwrap()
            .into_iter()
            .map(|env| (env.name, env.icon, env.color))
            .collect();
        let expected = [
            ("Home", Some("House"), Some("orange")),
            ("Computer", Some("Laptop"), Some("blue")),
            ("Phone", Some("Phone"), Some("teal")),
            ("Town", Some("City"), Some("violet")),
            ("Something", None, None),
            (" HOUSE ", Some("House"), Some("orange")),
            ("Desk", Some("Laptop"), Some("blue")),
            ("CALLS", Some("Phone"), Some("teal")),
            ("Outside", Some("City"), Some("violet")),
            ("Work", Some("Buildings"), Some("slate")),
            ("Shopping", Some("ShoppingCart"), Some("amber")),
            ("Driving", Some("Car"), Some("rose")),
            ("Garden", Some("Tree"), Some("green")),
            ("Other", Some("MapPin"), None),
        ]
        .map(|(name, icon, color)| {
            (
                name.to_owned(),
                icon.map(str::to_owned),
                color.map(str::to_owned),
            )
        });
        assert_eq!(actual, expected, "migrated ids keep the old order");
    }

    #[tokio::test]
    async fn item_keys_backfill_in_creation_order_and_never_reuse_numbers() {
        let pool = pool_at(7).await;
        run(&pool, &[
            "INSERT INTO goals (id, name, created_at) VALUES (1, 'Late goal', '2026-12-03T00:00:00Z'), (2, 'Tie goal', '2026-12-02T00:00:00Z')",
            "INSERT INTO projects (id, name, created_at) VALUES (1, 'Tie project', '2026-12-02T00:00:00Z')",
            "INSERT INTO tasks (id, name, created_at) VALUES (2, 'Tie task', '2026-12-02T00:00:00Z'), (1, 'Tie task, lower id', '2026-12-02T00:00:00Z'), (3, 'First task', '2026-12-01T00:00:00Z')",
        ]).await;
        migrate_to(&pool, 8).await;
        let keys = async || -> Vec<String> {
            sqlx::query_scalar(
                "SELECT key || ' ' || name FROM (
                     SELECT 'G-' || number AS key, number, name FROM goals
                     UNION ALL SELECT 'P-' || number, number, name FROM projects
                     UNION ALL SELECT 'T-' || number, number, name FROM tasks
                 ) ORDER BY number",
            )
            .fetch_all(&pool)
            .await
            .unwrap()
        };
        assert_eq!(
            keys().await,
            [
                "T-1 First task",
                "G-2 Tie goal",
                "P-3 Tie project",
                "T-4 Tie task, lower id",
                "T-5 Tie task",
                "G-6 Late goal",
            ]
        );

        // New items continue the shared sequence, and a deleted item's number is never reused.
        run(
            &pool,
            &[
                "INSERT INTO projects (name) VALUES ('New project')",
                "DELETE FROM projects WHERE name = 'New project'",
                "INSERT INTO tasks (name) VALUES ('After delete')",
                "INSERT INTO goals (name) VALUES ('Next goal')",
            ],
        )
        .await;
        assert_eq!(keys().await[6..], ["T-8 After delete", "G-9 Next goal"]);
    }

    #[tokio::test]
    async fn keys_are_a_realm_prefix_and_a_number_from_the_realms_sequence() {
        let pool = pool_at(i64::MAX).await;
        let create = async |kind, data| crate::writes::create(&pool, kind, data).await.unwrap();
        let goal = create(Kind::Goal, json!({ "name": "Goal", "realm": "life" })).await;
        let routine = create(Kind::Routine, json!({ "name": "R", "parent": goal["key"] })).await;
        crate::realms::create(&pool, json!({ "prefix": "hmlb", "name": "HomeLab" }))
            .await
            .unwrap();
        let other = create(Kind::Task, json!({ "name": "Other", "realm": "HMLB" })).await;
        let task = create(Kind::Task, json!({ "name": "T", "realm": "LIFE" })).await;
        // Goals, tasks and routines share their realm's sequence; each realm counts from 1.
        let keys = [&goal, &routine, &other, &task].map(|t| t["key"].as_str().unwrap());
        assert_eq!(keys, ["LIFE-1", "LIFE-2", "HMLB-1", "LIFE-3"]);
        assert_eq!(
            (&goal["realm"], &other["realm"]),
            (&json!("LIFE"), &json!("HMLB"))
        );

        let mut conn = pool.acquire().await.unwrap();
        let mut find = async |key: &str| find_key(&mut conn, key).await;
        assert_eq!(find(" life-2 ").await.unwrap().kind, Kind::Routine);
        assert_eq!(find("Hmlb-1").await.unwrap().kind, Kind::Task);
        assert_eq!(find("LIFE-1").await.unwrap().kind, Kind::Goal);
        let error = find("LIFE-7").await.unwrap_err();
        assert_eq!(
            (error.0, error.1.as_str()),
            (StatusCode::NOT_FOUND, "LIFE-7 not found")
        );
        for retired in ["G-1", "t-2", "R-2", "P-1"] {
            let error = find(retired).await.unwrap_err();
            assert_eq!(error.0, StatusCode::BAD_REQUEST, "{retired}");
            assert!(error.1.contains("retired"), "{}", error.1);
        }
        for invalid in [
            "LIFE7",
            "LIFE-0",
            "LIFE-01",
            "LIFE--1",
            "-1",
            "LIFE-",
            "ABCDEFGHIJK-1",
            "LIFE-1x",
        ] {
            let error = find(invalid).await.unwrap_err();
            assert_eq!(
                error.1,
                format!(
                    "Invalid key '{invalid}'; expected a realm prefix and a number such as LIFE-12"
                )
            );
        }
        let error = find("XYZ-1").await.unwrap_err();
        assert_eq!(
            (error.0, error.1.as_str()),
            (
                StatusCode::BAD_REQUEST,
                "Invalid key 'XYZ-1': no realm has the prefix XYZ"
            )
        );
        assert_eq!(
            resolve(&mut conn, "LIFE-2", "update_task", &[Kind::Task])
                .await
                .unwrap_err()
                .1,
            "LIFE-2 is a routine, but update_task needs a task"
        );
    }

    /// Every row of every table, as JSON text in rowid order.
    async fn dump(pool: &SqlitePool) -> Vec<String> {
        let mut rows = Vec::new();
        for table in TABLES {
            let columns: String =
                // `number` is new in 0008, which this dump spans.
                sqlx::query_scalar(
                    "SELECT group_concat(name, ', ') FROM pragma_table_info(?) WHERE name != 'number'",
                )
                    .bind(table)
                    .fetch_one(pool)
                    .await
                    .unwrap();
            let sql = format!(
                "SELECT json_group_array(json_array({columns})) FROM (SELECT * FROM {table} ORDER BY rowid)"
            );
            rows.push(sqlx::query_scalar(&sql).fetch_one(pool).await.unwrap());
        }
        rows
    }

    async fn violations(pool: &SqlitePool) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM pragma_foreign_key_check")
            .fetch_one(pool)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn parentless_projects_migration_keeps_every_row_and_link() {
        let pool = pool_at(4).await;
        run(&pool, &[
            "INSERT INTO goals (id, name) VALUES (1, 'Goal')",
            "INSERT INTO backlog_lists (id, name) VALUES (1, 'List')",
            "INSERT INTO projects (id, name, parent_goal_id, position, pinned, pinned_at) VALUES (10, 'Outer', 1, 0, 1, '2026-12-01T00:00:00Z')",
            "INSERT INTO projects (id, name, parent_project_id, position, backlog_list_id, backlog_position) VALUES (11, 'Inner', 10, 1, 1, 0)",
            "INSERT INTO tasks (id, name, parent_project_id) VALUES (20, 'Deep task', 11), (21, 'Outer task', 10)",
            "INSERT INTO tasks (id, name) VALUES (22, 'Loose task')",
            "INSERT INTO steps (id, task_id, text) VALUES (40, 20, 'Step')",
            "INSERT INTO step_environments (step_id, environment_id) VALUES (40, 1)",
            "INSERT INTO routines (id, name, parent_project_id) VALUES (30, 'Routine', 11)",
            "INSERT INTO routine_ticks (routine_id, date, value) VALUES (30, '2026-12-01', 'success')",
            "INSERT INTO labels (id, name) VALUES (1, 'a'), (2, 'b')",
            "INSERT INTO item_labels (label_id, project_id) VALUES (1, 10), (2, 11)",
            "INSERT INTO item_labels (label_id, task_id) VALUES (1, 20)",
            "INSERT INTO comments (project_id, body) VALUES (10, 'on outer'), (11, 'on inner')",
            "INSERT INTO comments (task_id, body) VALUES (20, 'on task')",
            "INSERT INTO comments (routine_id, body) VALUES (30, 'on routine')",
        ]).await;
        let before = dump(&pool).await;
        assert!(before.iter().all(|rows| rows != "[]"), "{before:?}");

        migrate_to(&pool, 8).await;
        assert_eq!(dump(&pool).await, before);
        let foreign_keys: bool = sqlx::query_scalar("PRAGMA foreign_keys")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(foreign_keys, "foreign keys are back on");
        assert_eq!(violations(&pool).await, 0);

        // The relaxed CHECK: no parent is fine, two parents are not, and cascades still work.
        sqlx::query("INSERT INTO projects (id, name) VALUES (12, 'Free')")
            .execute(&pool)
            .await
            .unwrap();
        let both =
            "INSERT INTO projects (name, parent_goal_id, parent_project_id) VALUES ('Both', 1, 10)";
        assert!(sqlx::query(both).execute(&pool).await.is_err());
        sqlx::query("DELETE FROM projects WHERE id = 11")
            .execute(&pool)
            .await
            .unwrap();
        let left: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM tasks), (SELECT count(*) FROM routines), (SELECT count(*) FROM comments)",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(left, (2, 0, 1));
    }

    #[tokio::test]
    async fn backlog_status_migration_maps_draft_and_todo_and_keeps_keys() {
        let pool = pool_at(8).await;
        run(&pool, &[
            "INSERT INTO goals (id, name, status) VALUES (1, 'Draft goal', 'draft'), (2, 'Busy goal', 'in_progress')",
            "INSERT INTO routines (id, name, status, parent_goal_id) VALUES (1, 'Draft routine', 'draft', 2)",
            "INSERT INTO projects (id, name, status, parent_goal_id) VALUES (1, 'Todo project', 'todo', 1), (2, 'Draft project', 'draft', 1), (3, 'Busy project', 'in_progress', NULL)",
            "INSERT INTO tasks (id, name, status, parent_project_id) VALUES (1, 'Unpinned todo', 'todo', 1), (2, 'Done task', 'done', 1)",
            "INSERT INTO tasks (id, name, status, pinned, pinned_at) VALUES (3, 'Pinned todo', 'todo', 1, '2026-12-01T00:00:00Z')",
            "INSERT INTO comments (task_id, body) VALUES (1, 'kept')",
        ]).await;
        let rows = async |table: &str| -> Vec<(i64, i64, String)> {
            sqlx::query_as(&format!(
                "SELECT id, number, status FROM {table} ORDER BY id"
            ))
            .fetch_all(&pool)
            .await
            .unwrap()
        };
        let (goals, projects, tasks) = (
            rows("goals").await,
            rows("projects").await,
            rows("tasks").await,
        );

        migrate_to(&pool, 9).await;
        let status =
            |rows: Vec<(i64, i64, String)>| rows.into_iter().map(|r| r.2).collect::<Vec<_>>();
        let numbers =
            |rows: &[(i64, i64, String)]| rows.iter().map(|r| (r.0, r.1)).collect::<Vec<_>>();
        let (goals_after, projects_after, tasks_after) = (
            rows("goals").await,
            rows("projects").await,
            rows("tasks").await,
        );
        assert_eq!(numbers(&goals_after), numbers(&goals));
        assert_eq!(numbers(&projects_after), numbers(&projects));
        assert_eq!(numbers(&tasks_after), numbers(&tasks));
        assert_eq!(status(goals_after), ["backlog", "in_progress"]);
        assert_eq!(
            status(projects_after),
            ["backlog", "backlog", "in_progress"]
        );
        let routine: (String, i64) =
            sqlx::query_as("SELECT status, parent_goal_id FROM routines WHERE id = 1")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(
            routine,
            ("draft".to_owned(), 2),
            "routines keep draft (until 0011) and their goal"
        );
        assert!(
            sqlx::query("INSERT INTO projects (name, status) VALUES ('x', 'draft')")
                .execute(&pool)
                .await
                .is_err(),
            "projects no longer allow draft"
        );
        assert_eq!(status(tasks_after), ["backlog", "done", "todo"]);
        assert_eq!(violations(&pool).await, 0);

        // The number triggers survive the rebuild, and the new default is backlog.
        run(
            &pool,
            &[
                "INSERT INTO tasks (name) VALUES ('New')",
                "INSERT INTO projects (name) VALUES ('New')",
            ],
        )
        .await;
        let new: Vec<(i64, String)> = sqlx::query_as(
            "SELECT number, status FROM tasks WHERE name = 'New'
             UNION ALL SELECT number, status FROM projects WHERE name = 'New'",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(new, [(9, "backlog".into()), (10, "backlog".into())]);
    }

    #[tokio::test]
    async fn parentless_projects_migration_refuses_to_run_with_foreign_keys_on() {
        let pool = pool_at(4).await;
        run(
            &pool,
            &[
                "INSERT INTO goals (id, name) VALUES (1, 'Goal')",
                "INSERT INTO projects (id, name, parent_goal_id) VALUES (10, 'P', 1)",
            ],
        )
        .await;
        assert!(sqlx::migrate!().run(&pool).await.is_err());
        let projects: i64 = sqlx::query_scalar("SELECT count(*) FROM projects")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(projects, 1);
    }

    /// The rows of each `;`-terminated statement in `script`, as `|`-separated text like the
    /// sqlite3 shell's list mode.
    async fn facts(pool: &SqlitePool, script: &str) -> Vec<String> {
        let script = (script.lines())
            .filter(|line| !line.starts_with("--"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut lines = Vec::new();
        for sql in script.split(";\n").map(str::trim).filter(|s| !s.is_empty()) {
            for row in sqlx::query(sql).fetch_all(pool).await.unwrap() {
                let cells = (0..row.len())
                    .map(|i| row.try_get_unchecked::<Option<String>, _>(i).unwrap())
                    .map(Option::unwrap_or_default);
                lines.push(cells.collect::<Vec<_>>().join("|"));
            }
        }
        lines
    }

    #[tokio::test]
    async fn tickets_migration_keeps_every_row_relationship_and_order() {
        let pool = pool_at(10).await;
        sqlx::raw_sql(include_str!(
            "../tests/fixtures/0010_every_relationship.sql"
        ))
        .execute(&pool)
        .await
        .unwrap();
        let before = facts(&pool, include_str!("../tests/fixtures/0010_facts.sql")).await;
        migrate_to(&pool, 11).await;
        let after = facts(&pool, include_str!("../tests/fixtures/0011_facts.sql")).await;

        // Only the intended changes: goal colors go, and routines in draft move to backlog.
        let expected = before
            .iter()
            .filter(|line| !line.starts_with("goal_color|"))
            .map(|line| {
                if line.starts_with("ticket|R-") {
                    line.replace("|draft|", "|backlog|")
                } else {
                    line.clone()
                }
            })
            .collect::<Vec<_>>();
        assert_eq!(after, expected);
        for fact in [
            // Keys and numbers: routines numbered after the highest key, in creation order.
            "count|routine|3",
            "ticket|R-12|routine|2|'routine #2'|''|backlog|P-3|2||1|2026-02-03T00:00:00Z|2026-01-06T00:00:00Z|",
            "ticket|T-11|task|5|'task #5 reused rowid'|''|in_progress||0||0||2026-01-06T00:00:00Z|",
            "ticket|P-4|project|2|'project #2'|''|backlog|P-3|1||0||2026-01-03T00:00:00Z|",
            "schedule|R-14|127|1|2026-01-01|07:30",
            "tick|R-12|2026-01-08|success|2026-01-08T09:00:00Z",
            "comment|R-12|1|'comment #6 on draft routine'|2026-01-01T00:00:00Z|",
            "step|T-6|1|'step #2'|todo|2026-02-10|1|2026-02-04T00:00:00Z|2026-01-04T00:00:01Z|",
            "link|2|relates_to|P-3|T-6|2026-01-09T00:00:00Z",
            "backlog|T-8|list #2|",
            "next_number|15",
        ] {
            // Prefixes: rows the fixture updates get its run time as `updated_at`.
            assert!(
                after.iter().any(|line| line.starts_with(fact)),
                "{fact}\n{after:#?}"
            );
        }
        assert!(before.iter().any(|line| line.starts_with("goal_color|")));
        assert_eq!(violations(&pool).await, 0);

        // Every id is a canonical version 7 UUID, and UUID order is the old id order.
        let ids: Vec<(String, String)> = sqlx::query_as(
            "SELECT 'tickets', id FROM tickets UNION ALL SELECT 'steps', id FROM steps
             UNION ALL SELECT 'ticket_comments', id FROM ticket_comments UNION ALL SELECT 'ticket_links', id FROM ticket_links
             UNION ALL SELECT 'labels', id FROM labels UNION ALL SELECT 'spaces', id FROM spaces
             UNION ALL SELECT 'environments', id FROM environments UNION ALL SELECT 'backlog_lists', id FROM backlog_lists
             UNION ALL SELECT 'routine_ticks', id FROM routine_ticks",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(ids.len(), 41);
        for (table, id) in &ids {
            let parsed = Uuid::parse_str(id).unwrap();
            assert_eq!(parsed.get_version_num(), 7, "{table} {id}");
            assert_eq!(&parsed.to_string(), id, "{table} {id}");
        }
        let order: Vec<String> = sqlx::query_scalar(
            "SELECT t || ' ' || group_concat(old, ',') FROM (
                 SELECT 'ticket:' || type AS t, id, substr(name, instr(name, '#') + 1) AS old FROM tickets
                 UNION ALL SELECT 'step', id, substr(text, instr(text, '#') + 1) FROM steps
                 UNION ALL SELECT 'comment', id, substr(body, instr(body, '#') + 1, 1) FROM ticket_comments
                 UNION ALL SELECT 'label', id, substr(name, instr(name, '#') + 1) FROM labels
                 UNION ALL SELECT 'backlog_list', id, substr(name, instr(name, '#') + 1) FROM backlog_lists
                 ORDER BY t, id
             ) GROUP BY t ORDER BY t",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            order,
            [
                "backlog_list 1,2",
                "comment 1,2,3,4,5,6",
                "label 1,2",
                "step 1,2,3,4,5",
                "ticket:goal 1,2",
                "ticket:project 1,2,3",
                "ticket:routine 1,2,3",
                "ticket:task 1,2,3,4,5 reused rowid",
            ]
        );

        // Cascades take everything a ticket owns; a parent deleted by raw SQL leaves its
        // children without a parent.
        let count =
            async |sql: &str| -> i64 { sqlx::query_scalar(sql).fetch_one(&pool).await.unwrap() };
        run(&pool, &["DELETE FROM tickets WHERE number = 6"]).await;
        assert_eq!(
            count(
                "SELECT (SELECT count(*) FROM steps) * 1000 + (SELECT count(*) FROM step_environments) * 100
                 + (SELECT count(*) FROM ticket_comments) * 10 + (SELECT count(*) FROM ticket_links)"
            )
            .await,
            2 * 1000 + 100 + 4 * 10 + 2
        );
        run(&pool, &["DELETE FROM tickets WHERE number = 1"]).await;
        let orphans: Vec<(i64, Option<String>)> = sqlx::query_as(
            "SELECT number, parent_id FROM tickets WHERE number IN (3, 8, 14) ORDER BY number",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(orphans, [(3, None), (8, None), (14, None)]);
        assert_eq!(
            count("SELECT count(*) FROM routine_schedules s JOIN tickets t ON t.id = s.ticket_id WHERE t.number = 14").await,
            1
        );
        run(
            &pool,
            &[
                "DELETE FROM tickets WHERE number = 14",
                "DELETE FROM backlog_lists WHERE name = 'list #1'",
            ],
        )
        .await;
        assert_eq!(count("SELECT count(*) FROM routine_ticks").await, 1);
        assert_eq!(
            count("SELECT count(*) FROM backlog_entries WHERE list_id IS NULL").await,
            4
        );
        assert_eq!(violations(&pool).await, 0);

        // After 0012 (the three projects take 15 to 17), Focus still renders with a parentless
        // routine, and numbers are never reused.
        migrate(&pool).await.unwrap();
        crate::pages::focus(&pool, None, false, false, None)
            .await
            .unwrap();
        let new = |name| json!({ "name": name, "realm": "LIFE" });
        let task = crate::writes::create(&pool, Kind::Task, new("New"))
            .await
            .unwrap();
        assert_eq!(task["key"], "LIFE-18");
        run(&pool, &["DELETE FROM tickets WHERE number = 18"]).await;
        let task = crate::writes::create(&pool, Kind::Task, new("Next"))
            .await
            .unwrap();
        assert_eq!(task["key"], "LIFE-19");
    }

    #[tokio::test]
    async fn projects_migration_renumbers_projects_as_tasks_and_keeps_everything_else() {
        let pool = pool_at(11).await;
        sqlx::raw_sql(include_str!("../tests/fixtures/0011_projects.sql"))
            .execute(&pool)
            .await
            .unwrap();
        let script = include_str!("../tests/fixtures/0012_facts.sql");
        let before = facts(&pool, script).await;
        migrate(&pool).await.unwrap();
        let after = facts(&pool, script).await;

        // Former projects become tasks numbered above the sequence (12), in old-number order.
        let renumbered = [
            ("project-certs", "14"),
            ("project-garage", "16"),
            ("project-proxy", "13"),
            ("project-spring", "15"),
        ];
        let expected = before
            .iter()
            .map(|line| {
                let mut cells = line.split('|').collect::<Vec<_>>();
                if cells[0] == "ticket" && cells[2] == "project" {
                    cells[2] = "task";
                    cells[3] = renumbered.iter().find(|(id, _)| *id == cells[1]).unwrap().1;
                }
                cells.join("|")
            })
            .collect::<Vec<_>>();
        assert_eq!(after, expected);
        assert!(
            after.iter().any(|line| line.contains("|see P-3|")),
            "text keeps old keys"
        );
        let next: i64 = sqlx::query_scalar("SELECT last_number FROM key_sequences")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(next, 16);
        assert_eq!(violations(&pool).await, 0);
        let mut conn = pool.acquire().await.unwrap();
        assert_eq!(
            find_key(&mut conn, "LIFE-13").await.unwrap().id,
            "project-proxy"
        );
        assert_eq!(
            find_key(&mut conn, "LIFE-2").await.unwrap_err().1,
            "LIFE-2 not found"
        );
        let error = find_key(&mut conn, "P-2").await.unwrap_err();
        assert_eq!(
            (error.0, error.1.starts_with("Invalid key 'P-2'")),
            (StatusCode::BAD_REQUEST, true)
        );
        drop(conn);

        // Pages read the new tree: progress rolls up steps through every level.
        let detail = async |key: &str| {
            let mut conn = pool.acquire().await.unwrap();
            let ticket = find_key(&mut conn, key).await.unwrap();
            drop(conn);
            crate::pages::detail(&pool, &ticket).await.unwrap()
        };
        let progress = async |key: &str| detail(key).await["progress"].clone();
        // LIFE-14 Certificates: LIFE-4 with one of two steps done. LIFE-13 Proxy adds LIFE-5, done and empty.
        assert_eq!(progress("LIFE-4").await, json!({ "done": 1, "total": 2 }));
        assert_eq!(progress("LIFE-14").await, json!({ "done": 1, "total": 2 }));
        assert_eq!(progress("LIFE-13").await, json!({ "done": 2, "total": 3 }));
        assert_eq!(progress("LIFE-1").await, json!({ "done": 2, "total": 3 }));
        let proxy = detail("LIFE-13").await;
        let children = |item: &Value| {
            (item["children"].as_array().unwrap().iter())
                .map(|c| c["key"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(children(&proxy), ["LIFE-14", "LIFE-5", "LIFE-6"]);
        assert_eq!(children(&proxy["children"][0]), ["LIFE-4"]);
        assert_eq!(proxy["breadcrumb"][0]["key"], "LIFE-1");
        assert_eq!(proxy["labels"], json!(["infra"]));
        assert_eq!(proxy["links"][0]["item"]["key"], "LIFE-4");
        assert_eq!(
            detail("LIFE-6").await["parent"],
            json!({ "kind": "task", "key": "LIFE-13" })
        );
        assert_eq!(
            detail("LIFE-4").await["effective_spaces"],
            json!(["homelab"])
        );

        // The pinned project is a Board card; the nested backlog task hides behind its parent.
        let board = crate::pages::board(&pool, true, &Default::default(), None, None)
            .await
            .unwrap();
        assert_eq!(board["columns"][1]["items"][0]["task"]["key"], "LIFE-13");
        let backlog = crate::pages::backlog(&pool, None, None).await.unwrap();
        assert_eq!(backlog["lists"][0]["items"].as_array().unwrap().len(), 1);
        assert_eq!(backlog["lists"][0]["items"][0]["key"], "LIFE-15");
        let general = (backlog["general"].as_array().unwrap().iter())
            .map(|row| row["key"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(general, ["LIFE-16", "LIFE-10"]);
        let goals = crate::pages::goals(&pool, None).await.unwrap();
        assert_eq!(goals["no_goal"].as_array().unwrap().len(), 1);
        assert_eq!(goals["no_goal"][0]["key"], "LIFE-15");

        // New numbers continue above every old and new one, and a second run changes nothing.
        let task =
            crate::writes::create(&pool, Kind::Task, json!({ "name": "New", "realm": "LIFE" }))
                .await
                .unwrap();
        assert_eq!(task["key"], "LIFE-17");
        run(&pool, &["DELETE FROM tickets WHERE number = 17"]).await;
        migrate(&pool).await.unwrap();
        assert_eq!(facts(&pool, script).await, after);
    }

    #[tokio::test]
    async fn projects_migration_allocates_above_tickets_ahead_of_the_sequence() {
        let pool = pool_at(11).await;
        sqlx::raw_sql(include_str!("../tests/fixtures/0011_projects.sql"))
            .execute(&pool)
            .await
            .unwrap();
        run(
            &pool,
            &[
                "UPDATE tickets SET number = 25 WHERE id = 'task-loose'",
                "UPDATE tickets SET status = 'done' WHERE id = 'project-proxy'",
            ],
        )
        .await;
        migrate(&pool).await.unwrap();

        let board = crate::pages::board(&pool, true, &Default::default(), None, None)
            .await
            .unwrap();
        assert_eq!(board["columns"][3]["items"][0]["task"]["key"], "LIFE-26");
        let task =
            crate::writes::create(&pool, Kind::Task, json!({ "name": "New", "realm": "LIFE" }))
                .await
                .unwrap();
        assert_eq!(task["key"], "LIFE-30");
    }

    #[tokio::test]
    async fn realms_migration_moves_everything_into_life_and_keeps_every_number() {
        let pool = pool_at(12).await;
        sqlx::raw_sql(include_str!("../tests/fixtures/0012_realms.sql"))
            .execute(&pool)
            .await
            .unwrap();
        let script = include_str!("../tests/fixtures/0013_facts.sql");
        let before = facts(&pool, script).await;
        assert_eq!(
            before.iter().filter(|l| l.starts_with("ticket|")).count(),
            7
        );
        migrate(&pool).await.unwrap();
        // Ids, numbers, relationships and text don't change, old keys in text included.
        assert_eq!(facts(&pool, script).await, before);
        assert_eq!(violations(&pool).await, 0);

        let realms = crate::realms::list(&mut pool.acquire().await.unwrap())
            .await
            .unwrap();
        assert_eq!(realms.len(), 1);
        let life = &realms[0];
        assert_eq!(
            (
                &*life.prefix,
                &*life.name,
                &*life.color,
                life.position,
                life.ticket_count
            ),
            ("LIFE", "Life", "lavender", 0, 7)
        );
        assert_eq!(Uuid::parse_str(&life.id).unwrap().get_version_num(), 7);
        let count = async |sql: &str| -> i64 {
            sqlx::query_scalar(sql)
                .bind(&life.id)
                .fetch_one(&pool)
                .await
                .unwrap()
        };
        assert_eq!(
            count("SELECT count(*) FROM tickets WHERE realm_id <> ?").await,
            0
        );
        assert_eq!(
            count("SELECT count(*) FROM backlog_lists WHERE realm_id = ?").await,
            2
        );
        // The sequence keeps its high-water mark above the deleted numbers.
        assert_eq!(
            count("SELECT last_number FROM key_sequences WHERE realm = ?").await,
            11
        );
        assert_eq!(
            count("SELECT count(*) FROM key_sequences WHERE realm <> ?").await,
            0
        );

        let mut conn = pool.acquire().await.unwrap();
        assert_eq!(find_key(&mut conn, "LIFE-3").await.unwrap().id, "task-beds");
        assert_eq!(
            find_key(&mut conn, "life-5").await.unwrap().kind,
            Kind::Routine
        );
        assert_eq!(
            find_key(&mut conn, "LIFE-6").await.unwrap_err().0,
            StatusCode::NOT_FOUND
        );
        for old in ["T-3", "G-1", "R-5"] {
            assert_eq!(
                find_key(&mut conn, old).await.unwrap_err().0,
                StatusCode::BAD_REQUEST
            );
        }
        drop(conn);
        let beds = crate::pages::detail(&pool, &TicketRef::new(Kind::Task, "task-beds"))
            .await
            .unwrap();
        assert_eq!(
            (&beds["key"], &beds["realm"], &beds["parent"]["key"]),
            (&json!("LIFE-3"), &json!("LIFE"), &json!("LIFE-2"))
        );
        assert_eq!(beds["links"][0]["item"]["key"], "LIFE-4");
        let backlog = crate::pages::backlog(&pool, None, Some("LIFE"))
            .await
            .unwrap();
        assert_eq!(backlog["lists"][0]["realm"], "LIFE");
        assert_eq!(backlog["lists"][0]["items"][0]["key"], "LIFE-7");

        // New tickets take Life's next number; inserts must name a realm.
        let task =
            crate::writes::create(&pool, Kind::Task, json!({ "name": "New", "realm": "LIFE" }))
                .await
                .unwrap();
        assert_eq!(task["key"], "LIFE-12");
        assert!(
            sqlx::query(
                "INSERT INTO tickets (id, type, name, status) VALUES ('x', 'task', 'x', 'todo')"
            )
            .execute(&pool)
            .await
            .is_err(),
            "the '' default names no realm"
        );
        // A second run changes nothing.
        migrate(&pool).await.unwrap();
        assert_eq!(
            crate::realms::list(&mut pool.acquire().await.unwrap())
                .await
                .unwrap()
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn a_fresh_database_starts_with_life_and_the_schema_guards_prefixes() {
        let pool = pool_at(i64::MAX).await;
        let realms = crate::realms::list(&mut pool.acquire().await.unwrap())
            .await
            .unwrap();
        assert_eq!(
            realms.iter().map(|r| &*r.prefix).collect::<Vec<_>>(),
            ["LIFE"]
        );
        let task = crate::writes::create(
            &pool,
            Kind::Task,
            json!({ "name": "First", "realm": "LIFE" }),
        )
        .await
        .unwrap();
        assert_eq!(task["key"], "LIFE-1");
        let insert = async |prefix: &str| {
            sqlx::query("INSERT INTO realms (id, prefix, name, color) VALUES (?, ?, 'x', 'blue')")
                .bind(new_id())
                .bind(prefix)
                .execute(&pool)
                .await
        };
        for bad in ["T", "G", "life", "TOOLONGPREFIX", "", "A1", "LIFE"] {
            assert!(insert(bad).await.is_err(), "{bad}");
        }
        insert("WORK").await.unwrap();
        run(
            &pool,
            &["UPDATE realms SET prefix = 'JOB' WHERE prefix = 'WORK'"],
        )
        .await;
        // The old prefix is retired by the schema too.
        assert!(insert("WORK").await.is_err());
        run(&pool, &["DELETE FROM realms WHERE prefix = 'JOB'"]).await;
        assert!(insert("JOB").await.is_err());
    }

    #[tokio::test]
    async fn migration_requires_prepared_ids() {
        let pool = pool_at(10).await;
        let mut conn = pool.acquire().await.unwrap();
        sqlx::query("PRAGMA foreign_keys = OFF")
            .execute(&mut *conn)
            .await
            .unwrap();
        let err = sqlx::migrate!().run(&mut *conn).await.unwrap_err();
        assert!(err.to_string().contains("complete Rust id map"), "{err}");
        let version: i64 = sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations")
            .fetch_one(&mut *conn)
            .await
            .unwrap();
        assert_eq!(version, 10);
        let tickets: i64 =
            sqlx::query_scalar("SELECT count(*) FROM sqlite_schema WHERE name = 'tickets'")
                .fetch_one(&mut *conn)
                .await
                .unwrap();
        assert_eq!(tickets, 0);
    }
}
