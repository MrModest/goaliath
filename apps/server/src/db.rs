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
use sqlx::migrate::MigrateError;
use sqlx::{FromRow, SqliteConnection, SqlitePool};
use uuid::Uuid;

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

/// sqlx's checksum of migration 0001 as v0.24.0 and earlier shipped it, before the squash.
const LEGACY_INIT_CHECKSUM: &str = "518a906b3ac84340b5446e44868238e27dd6a2c7dfb81dd0dd0f6b9e20dbc18ec7530f6452879ab6bd6d9bfe225688df";

/// Applies the schema with foreign keys off, so a migration that rebuilds a table doesn't cascade
/// deletes: SQLite ignores the pragma inside the transaction sqlx wraps each migration in. A
/// database from before the squash (v0.24.0 or earlier) is refused before any migration runs.
pub async fn migrate(pool: &SqlitePool) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let mut conn = pool.acquire().await?;
    sqlx::query("PRAGMA foreign_keys = OFF")
        .execute(&mut *conn)
        .await?;
    let result = sqlx::migrate!().run(&mut *conn).await;
    sqlx::query("PRAGMA foreign_keys = ON")
        .execute(&mut *conn)
        .await?;
    if let Err(MigrateError::VersionMissing(_) | MigrateError::VersionMismatch(_)) = result {
        let legacy: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM _sqlx_migrations WHERE version = 1 AND lower(hex(checksum)) = ?)",
        )
        .bind(LEGACY_INIT_CHECKSUM)
        .fetch_one(&mut *conn)
        .await?;
        if legacy {
            return Err("This database was created by Goaliath v0.24.0 or earlier. This version \
                 starts from a new schema and cannot open it; your data was not changed. Keep \
                 running v0.24.0 on this database, or point GOALIATH_DB at a new file to start fresh."
                .into());
        }
    }
    Ok(result?)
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
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

    async fn fresh() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                SqliteConnectOptions::new()
                    .in_memory(true)
                    .foreign_keys(true),
            )
            .await
            .unwrap();
        migrate(&pool).await.unwrap();
        pool
    }

    async fn foreign_keys(pool: &SqlitePool) -> bool {
        sqlx::query_scalar("PRAGMA foreign_keys")
            .fetch_one(pool)
            .await
            .unwrap()
    }

    async fn run<S: AsRef<str>>(pool: &SqlitePool, statements: &[S]) {
        for sql in statements {
            sqlx::query(sql.as_ref()).execute(pool).await.unwrap();
        }
    }

    #[tokio::test]
    async fn keys_are_a_realm_prefix_and_a_number_from_the_realms_sequence() {
        let pool = fresh().await;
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

    #[tokio::test]
    async fn a_fresh_database_starts_with_life_and_the_schema_guards_prefixes() {
        let pool = fresh().await;
        let realms = crate::realms::list(&mut pool.acquire().await.unwrap())
            .await
            .unwrap();
        assert_eq!(
            realms.iter().map(|r| &*r.prefix).collect::<Vec<_>>(),
            ["LIFE"]
        );
        assert_eq!(Uuid::parse_str(&realms[0].id).unwrap().get_version_num(), 7);
        let sequences: Vec<(String, i64)> =
            sqlx::query_as("SELECT realm, last_number FROM key_sequences")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(sequences, [(realms[0].id.clone(), 0)]);
        // The default environments, in this order, with canonical UUIDv7 ids.
        let environments = environments(&pool).await.unwrap();
        let actual: Vec<_> = (environments.iter())
            .map(|env| (&*env.name, env.icon.as_deref(), env.color.as_deref()))
            .collect();
        assert_eq!(
            actual,
            [
                ("Home", Some("House"), Some("orange")),
                ("Computer", Some("Laptop"), Some("blue")),
                ("Phone", Some("Phone"), Some("teal")),
                ("Town", Some("City"), Some("violet")),
            ]
        );
        for env in &environments {
            let id = Uuid::parse_str(&env.id).unwrap();
            assert_eq!((id.get_version_num(), id.to_string()), (7, env.id.clone()));
        }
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
    async fn the_schema_cascades_what_a_ticket_owns_and_never_reuses_a_number() {
        let pool = fresh().await;
        let create = async |kind, data| crate::writes::create(&pool, kind, data).await.unwrap();
        let goal = create(Kind::Goal, json!({ "name": "Goal", "realm": "LIFE" })).await;
        let task = create(Kind::Task, json!({ "name": "Task", "parent": goal["key"] })).await;
        create(
            Kind::Task,
            json!({ "name": "Child", "parent": task["key"] }),
        )
        .await;
        create(Kind::Routine, json!({ "name": "R", "parent": task["key"] })).await;
        let id = async |number: i64| -> String {
            sqlx::query_scalar("SELECT id FROM tickets WHERE number = ?")
                .bind(number)
                .fetch_one(&pool)
                .await
                .unwrap()
        };
        let (task_id, child_id, routine_id) = (&*id(2).await, &*id(3).await, &*id(4).await);
        let env: String = sqlx::query_scalar("SELECT min(id) FROM environments")
            .fetch_one(&pool)
            .await
            .unwrap();
        let realm: String = sqlx::query_scalar("SELECT id FROM realms")
            .fetch_one(&pool)
            .await
            .unwrap();
        for (sql, binds) in [
            (
                "INSERT INTO steps (id, ticket_id, text) VALUES ('s', ?, 'x')",
                vec![task_id],
            ),
            ("INSERT INTO step_environments VALUES ('s', ?)", vec![&env]),
            (
                "INSERT INTO ticket_comments (id, ticket_id, body) VALUES ('c', ?, 'x')",
                vec![task_id],
            ),
            ("INSERT INTO labels VALUES ('l', 'l')", vec![]),
            ("INSERT INTO ticket_labels VALUES (?, 'l')", vec![task_id]),
            ("INSERT INTO spaces VALUES ('sp', 'sp')", vec![]),
            ("INSERT INTO ticket_spaces VALUES (?, 'sp')", vec![task_id]),
            (
                "INSERT INTO ticket_links (id, type, from_id, to_id) VALUES ('k', 'blocks', ?, ?)",
                vec![task_id, routine_id],
            ),
            (
                "INSERT INTO routine_ticks (id, ticket_id, date, value) VALUES ('t', ?, '2026-12-01', 'success')",
                vec![routine_id],
            ),
            (
                "INSERT INTO backlog_lists (id, realm_id, name) VALUES ('b', ?, 'b')",
                vec![&realm],
            ),
            (
                "INSERT OR REPLACE INTO backlog_entries VALUES (?, 'b', 0)",
                vec![child_id],
            ),
        ] {
            let mut query = sqlx::query(sql);
            for bind in binds {
                query = query.bind(bind);
            }
            query.execute(&pool).await.unwrap();
        }
        let count =
            async |sql: &str| -> i64 { sqlx::query_scalar(sql).fetch_one(&pool).await.unwrap() };
        let owned = "SELECT (SELECT count(*) FROM steps) + (SELECT count(*) FROM step_environments)
            + (SELECT count(*) FROM ticket_comments) + (SELECT count(*) FROM ticket_labels)
            + (SELECT count(*) FROM ticket_spaces) + (SELECT count(*) FROM ticket_links)
            + (SELECT count(*) FROM routine_ticks) + (SELECT count(*) FROM routine_schedules)";
        assert_eq!(count(owned).await, 8);

        // A parent deleted by raw SQL leaves its children without a parent; what it owns goes.
        sqlx::query("DELETE FROM tickets WHERE id = ?")
            .bind(task_id)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(
            count("SELECT count(*) FROM tickets WHERE parent_id IS NULL").await,
            3
        );
        assert_eq!(
            count(owned).await,
            2,
            "the routine keeps its tick and schedule"
        );
        run(&pool, &["DELETE FROM backlog_lists WHERE id = 'b'"]).await;
        assert_eq!(
            count("SELECT count(*) FROM backlog_entries WHERE list_id IS NULL AND ticket_id = (SELECT id FROM tickets WHERE number = 3)").await,
            1
        );
        run(
            &pool,
            &[
                "DELETE FROM labels",
                "DELETE FROM spaces",
                "DELETE FROM environments",
            ],
        )
        .await;
        assert_eq!(
            count("SELECT count(*) FROM pragma_foreign_key_check").await,
            0
        );

        // The deleted LIFE-2 is never handed out again. An insert must name a realm, and
        // project is no longer a ticket type.
        let next = create(Kind::Task, json!({ "name": "Next", "realm": "LIFE" })).await;
        assert_eq!(next["key"], "LIFE-5");
        for sql in [
            "INSERT INTO tickets (id, type, name, status) VALUES ('x', 'task', 'x', 'todo')",
            "INSERT INTO backlog_lists (id, name) VALUES ('x', 'x')",
        ] {
            assert!(sqlx::query(sql).execute(&pool).await.is_err(), "{sql}");
        }
        let project = sqlx::query(
            "INSERT INTO tickets (id, realm_id, type, name, status) VALUES ('x', ?, 'project', 'x', 'todo')",
        )
        .bind(&realm)
        .execute(&pool)
        .await;
        assert!(project.is_err(), "project is not a ticket type");
    }

    #[tokio::test]
    async fn a_database_from_the_old_migrations_is_refused_and_its_data_kept() {
        let dir = std::env::temp_dir().join(format!("goaliath-old-{}", new_id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("old.db");
        let options = SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal);
        // What v0.24.0 leaves: thirteen applied migrations, the first with the old 0001's checksum.
        let pool = SqlitePoolOptions::new()
            .connect_with(options.clone())
            .await
            .unwrap();
        run(&pool, &[
            "CREATE TABLE _sqlx_migrations (version BIGINT PRIMARY KEY, description TEXT NOT NULL,
                 installed_on TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP, success BOOLEAN NOT NULL,
                 checksum BLOB NOT NULL, execution_time BIGINT NOT NULL)",
            "WITH RECURSIVE v (n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM v WHERE n < 13)
             INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
             SELECT n, 'old', 1, x'00', 0 FROM v",
            &format!("UPDATE _sqlx_migrations SET checksum = x'{LEGACY_INIT_CHECKSUM}' WHERE version = 1"),
            "CREATE TABLE tickets (id TEXT PRIMARY KEY)",
            // A cleanly stopped server leaves everything in the main file.
            "PRAGMA wal_checkpoint(TRUNCATE)",
        ]).await;
        pool.close().await;
        let files = || {
            let wal = std::fs::read(dir.join("old.db-wal")).unwrap_or_default();
            (std::fs::read(&path).unwrap(), wal)
        };
        let before = files();
        assert!(before.1.is_empty());

        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .unwrap();
        let error = migrate(&pool).await.unwrap_err().to_string();
        assert!(foreign_keys(&pool).await);
        pool.close().await;
        assert!(
            error.contains("created by Goaliath v0.24.0 or earlier"),
            "{error}"
        );
        assert!(error.contains("your data was not changed"), "{error}");
        assert!(error.contains("Keep running v0.24.0"), "{error}");
        assert!(files() == before, "the database files changed");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn a_newer_database_gets_sqlxs_error_and_foreign_keys_stay_on() {
        let pool = fresh().await;
        assert!(foreign_keys(&pool).await);
        // As after a downgrade from a release with a second migration.
        run(&pool, &["INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
             VALUES (2, 'future', 1, x'00', 0)"]).await;
        let error = migrate(&pool).await.unwrap_err().to_string();
        assert!(!error.contains("v0.24.0"), "{error}");
        assert!(error.contains("migration 2"), "{error}");
        assert!(foreign_keys(&pool).await);
    }
}
