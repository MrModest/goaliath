use std::collections::{BTreeMap, HashMap};

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, SqliteConnection, SqlitePool};

use crate::logic::{Calendar, DayTick, Schedule, today};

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

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Goal,
    Project,
    Task,
    Step,
    Routine,
    Environment,
    BacklogList,
    Comment,
}

impl Kind {
    pub fn name(self) -> &'static str {
        self.table().trim_end_matches('s')
    }

    pub fn missing(self, id: i64) -> Error {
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
            Self::Goal => "goals",
            Self::Project => "projects",
            Self::Task => "tasks",
            Self::Step => "steps",
            Self::Routine => "routines",
            Self::Environment => "environments",
            Self::BacklogList => "backlog_lists",
            Self::Comment => "comments",
        }
    }

    pub fn comment_column(self) -> Result<&'static str> {
        match self {
            Self::Goal => Ok("goal_id"),
            Self::Project => Ok("project_id"),
            Self::Task => Ok("task_id"),
            Self::Routine => Ok("routine_id"),
            _ => Err(Error::invalid("Invalid comment owner")),
        }
    }
}

/// A human-readable key such as `T-3`: the type's prefix and the number that goals, projects and
/// tasks share (migration 0008). Only the number is stored.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Key(pub Kind, pub i64);

impl std::fmt::Display for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let prefix = match self.0 {
            Kind::Goal => "G",
            Kind::Project => "P",
            Kind::Task => "T",
            _ => unreachable!("only goals, projects and tasks have keys"),
        };
        write!(f, "{prefix}-{}", self.1)
    }
}

impl Serialize for Key {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

/// The number in a key: `G`, `P` or `T` in any case, `-`, then digits. The prefix is not
/// checked against the item's type, because the number alone is unique.
pub fn key_number(text: &str) -> Option<i64> {
    let (prefix, digits) = text.split_once('-')?;
    let valid = matches!(prefix, "G" | "P" | "T" | "g" | "p" | "t")
        && !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit());
    valid.then(|| digits.parse().ok()).flatten()
}

/// The goal, project or task a key such as `t-3` names, whatever its prefix says.
pub async fn find_key(conn: &mut SqliteConnection, key: &str) -> Result<ParentRef> {
    let key = key.trim();
    let number = key_number(key).ok_or_else(|| {
        Error::invalid(format!(
            "Invalid key '{key}'; expected a prefix and a number such as G-1, P-2 or T-3"
        ))
    })?;
    let (kind, id) = sqlx::query_as::<_, (String, i64)>(
        "SELECT 'goal', id FROM goals WHERE number = ?1
         UNION ALL SELECT 'project', id FROM projects WHERE number = ?1
         UNION ALL SELECT 'task', id FROM tasks WHERE number = ?1",
    )
    .bind(number)
    .fetch_optional(conn)
    .await?
    .ok_or_else(|| Error::missing(&format!("item {}", key.to_uppercase())))?;
    let kind = Kind::parse(&kind, "", &[Kind::Goal, Kind::Project, Kind::Task])?;
    Ok(ParentRef { kind, id })
}

fn goal_key<S: serde::Serializer>(n: &i64, s: S) -> std::result::Result<S::Ok, S::Error> {
    Key(Kind::Goal, *n).serialize(s)
}

fn project_key<S: serde::Serializer>(n: &i64, s: S) -> std::result::Result<S::Ok, S::Error> {
    Key(Kind::Project, *n).serialize(s)
}

fn task_key<S: serde::Serializer>(n: &i64, s: S) -> std::result::Result<S::Ok, S::Error> {
    Key(Kind::Task, *n).serialize(s)
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct ParentRef {
    pub kind: Kind,
    pub id: i64,
}

#[derive(FromRow)]
pub struct Parents {
    parent_goal_id: Option<i64>,
    parent_project_id: Option<i64>,
}

impl Parents {
    pub fn get(&self) -> Option<ParentRef> {
        if let Some(id) = self.parent_goal_id {
            Some(ParentRef {
                kind: Kind::Goal,
                id,
            })
        } else {
            self.parent_project_id.map(|id| ParentRef {
                kind: Kind::Project,
                id,
            })
        }
    }
}

impl Serialize for Parents {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        self.get().serialize(serializer)
    }
}

#[derive(FromRow, Serialize)]
pub struct Pin {
    pub pinned: bool,
    pub pinned_at: Option<String>,
}

#[derive(FromRow, Serialize)]
pub struct Item {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub pin: Pin,
}

#[derive(FromRow, Serialize)]
pub struct Goal {
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub item: Item,
    #[serde(rename = "key", serialize_with = "goal_key")]
    pub number: i64,
    pub color: String,
    #[sqlx(json)]
    pub labels: Vec<String>,
    #[sqlx(json)]
    pub spaces: Vec<String>,
}

#[derive(FromRow, Serialize)]
pub struct Project {
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub item: Item,
    #[serde(rename = "key", serialize_with = "project_key")]
    pub number: i64,
    #[sqlx(flatten)]
    pub parent: Parents,
    #[serde(skip)]
    pub position: i64,
    #[sqlx(json)]
    pub labels: Vec<String>,
    #[sqlx(json)]
    pub spaces: Vec<String>,
}

#[derive(FromRow, Serialize)]
pub struct Task {
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub item: Item,
    #[serde(rename = "key", serialize_with = "task_key")]
    pub number: i64,
    #[sqlx(flatten)]
    pub parent: Parents,
    #[serde(skip)]
    pub position: i64,
    pub deadline: Option<NaiveDate>,
    #[sqlx(json)]
    pub labels: Vec<String>,
    #[sqlx(json)]
    pub spaces: Vec<String>,
}

#[derive(FromRow, Serialize)]
pub struct Step {
    pub id: i64,
    pub task_id: i64,
    pub text: String,
    pub status: String,
    pub due: Option<NaiveDate>,
    #[sqlx(json)]
    pub environment_ids: Vec<i64>,
    position: i64,
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub pin: Pin,
    created_at: String,
    pub updated_at: String,
}

#[derive(FromRow, Serialize)]
pub struct Routine {
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub item: Item,
    #[sqlx(flatten)]
    pub parent: Parents,
    #[serde(skip)]
    pub position: i64,
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub schedule: Schedule,
    pub time: Option<String>,
}

#[derive(FromRow, Serialize)]
pub struct Environment {
    pub id: i64,
    pub name: String,
    icon: Option<String>,
    color: Option<String>,
}

#[derive(FromRow, Serialize)]
pub struct BacklogList {
    pub id: i64,
    name: String,
    position: i64,
}

#[derive(FromRow, Serialize)]
pub struct Comment {
    id: i64,
    body: String,
    created_at: String,
    updated_at: String,
}

/// Runs the migrations on one connection with foreign keys off, as SQLite's table rebuild needs
/// (0005). sqlx wraps each migration in a transaction, where the pragma is a no-op, so it is set here.
pub async fn migrate(pool: &SqlitePool) -> std::result::Result<(), sqlx::migrate::MigrateError> {
    let mut conn = pool.acquire().await?;
    sqlx::query("PRAGMA foreign_keys = OFF")
        .execute(&mut *conn)
        .await?;
    let result = sqlx::migrate!().run(&mut *conn).await;
    sqlx::query("PRAGMA foreign_keys = ON")
        .execute(&mut *conn)
        .await?;
    result
}

pub async fn exists(conn: &mut SqliteConnection, kind: Kind, id: i64) -> Result<()> {
    let sql = format!("SELECT 1 FROM {} WHERE id = ?", kind.table());
    sqlx::query_scalar::<_, i64>(&sql)
        .bind(id)
        .fetch_optional(conn)
        .await?
        .ok_or_else(|| kind.missing(id))?;
    Ok(())
}

const STEP_SELECT: &str = "SELECT steps.*, (
    SELECT json_group_array(environment_id ORDER BY environment_id)
    FROM step_environments WHERE step_id = steps.id
) AS environment_ids FROM steps";

/// Goals, projects and tasks with their own `labels` and `spaces` (names, case-insensitive order).
fn labeled_select(kind: Kind) -> String {
    let table = kind.table();
    let column = kind.comment_column().unwrap();
    let names = |tags: &str, tag: &str| {
        format!(
            "(SELECT json_group_array({tags}.name ORDER BY {tags}.name)
              FROM item_{tags} JOIN {tags} ON {tags}.id = item_{tags}.{tag}_id
              WHERE item_{tags}.{column} = {table}.id)"
        )
    };
    format!(
        "SELECT {table}.*, {} AS labels, {} AS spaces FROM {table}",
        names("labels", "label"),
        names("spaces", "space")
    )
}

pub async fn entity(conn: &mut SqliteConnection, kind: Kind, id: i64) -> Result<Value> {
    let sql = match kind {
        Kind::Step => format!("{STEP_SELECT} WHERE id = ?"),
        Kind::Goal | Kind::Project | Kind::Task => {
            format!("{} WHERE {}.id = ?", labeled_select(kind), kind.table())
        }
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
        Kind::Goal => read!(Goal),
        Kind::Project => read!(Project),
        Kind::Task => read!(Task),
        Kind::Step => read!(Step),
        Kind::Routine => read!(Routine),
        Kind::Environment => read!(Environment),
        Kind::BacklogList => read!(BacklogList),
        Kind::Comment => read!(Comment),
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

pub async fn comments(pool: &SqlitePool, kind: Kind, id: i64) -> Result<Vec<Comment>> {
    let column = kind.comment_column()?;
    let mut tx = pool.begin().await?;
    exists(&mut tx, kind, id).await?;
    let sql =
        format!("SELECT * FROM comments WHERE {column} = ? ORDER BY created_at DESC, id DESC");
    Ok(sqlx::query_as(&sql).bind(id).fetch_all(&mut *tx).await?)
}

pub fn open(status: &str) -> bool {
    !matches!(status, "done" | "cancelled")
}

pub struct BacklogMember {
    pub kind: Kind,
    pub id: i64,
    pub list_id: Option<i64>,
}

pub async fn backlog_members(conn: &mut SqliteConnection) -> Result<Vec<BacklogMember>> {
    let rows = sqlx::query_as::<_, (bool, i64, Option<i64>)>(
        "SELECT is_project, id, backlog_list_id FROM (
             SELECT 1 AS is_project, id, backlog_list_id, backlog_position, created_at
               FROM projects WHERE status = 'backlog'
             UNION ALL
             SELECT 0, id, backlog_list_id, backlog_position, created_at
               FROM tasks WHERE status = 'backlog'
         ) ORDER BY backlog_position ASC NULLS LAST, created_at, is_project DESC, id",
    )
    .fetch_all(conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(is_project, id, list_id)| BacklogMember {
            kind: if is_project {
                Kind::Project
            } else {
                Kind::Task
            },
            id,
            list_id,
        })
        .collect())
}

// shortcut: page reads use a snapshot of the small prototype database; narrow the queries if it grows.
pub struct Data {
    pub today: NaiveDate,
    pub goals: BTreeMap<i64, Goal>,
    pub projects: BTreeMap<i64, Project>,
    pub tasks: BTreeMap<i64, Task>,
    pub routines: BTreeMap<i64, Routine>,
    pub steps: HashMap<i64, Vec<Step>>,
    pub ticks: HashMap<i64, BTreeMap<NaiveDate, DayTick>>,
    pub comment_counts: HashMap<i64, usize>,
}

impl Goal {
    pub fn key(&self) -> Key {
        Key(Kind::Goal, self.number)
    }
}

impl Project {
    pub fn key(&self) -> Key {
        Key(Kind::Project, self.number)
    }
}

impl Task {
    pub fn key(&self) -> Key {
        Key(Kind::Task, self.number)
    }
}

impl Data {
    pub async fn load(conn: &mut SqliteConnection) -> Result<Self> {
        macro_rules! items {
            ($kind:expr, $ty:ty) => {
                sqlx::query_as::<_, $ty>(&labeled_select($kind))
                    .fetch_all(&mut *conn)
                    .await?
                    .into_iter()
                    .map(|row| (row.item.id, row))
                    .collect()
            };
        }
        let goals = items!(Kind::Goal, Goal);
        let projects = items!(Kind::Project, Project);
        let tasks = items!(Kind::Task, Task);
        let routines = sqlx::query_as::<_, Routine>("SELECT * FROM routines")
            .fetch_all(&mut *conn)
            .await?
            .into_iter()
            .map(|row| (row.item.id, row))
            .collect();
        let mut steps = HashMap::<_, Vec<Step>>::new();
        for step in sqlx::query_as::<_, Step>(&format!("{STEP_SELECT} ORDER BY position, id"))
            .fetch_all(&mut *conn)
            .await?
        {
            steps.entry(step.task_id).or_default().push(step);
        }
        let mut ticks = HashMap::<_, BTreeMap<_, _>>::new();
        for row in sqlx::query_as::<_, TickRow>("SELECT * FROM routine_ticks")
            .fetch_all(&mut *conn)
            .await?
        {
            ticks
                .entry(row.routine_id)
                .or_default()
                .insert(row.day.date, row.day);
        }
        let comment_counts = sqlx::query_as::<_, (i64, i64)>(
            "SELECT task_id, count(*) FROM comments WHERE task_id IS NOT NULL GROUP BY task_id",
        )
        .fetch_all(conn)
        .await?
        .into_iter()
        .map(|(id, count)| (id, count as usize))
        .collect();
        Ok(Self {
            today: today(),
            goals,
            projects,
            tasks,
            routines,
            steps,
            ticks,
            comment_counts,
        })
    }

    pub fn steps(&self, id: i64) -> &[Step] {
        self.steps.get(&id).map_or(&[], Vec::as_slice)
    }

    pub fn calendar(&self, routine: &Routine) -> Calendar<'_> {
        Calendar {
            schedule: routine.schedule,
            today: self.today,
            ticks: self.ticks.get(&routine.item.id),
        }
    }
}

#[derive(FromRow)]
struct TickRow {
    routine_id: i64,
    #[sqlx(flatten)]
    day: DayTick,
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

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
        let mut conn = pool.acquire().await.unwrap();
        sqlx::query("PRAGMA foreign_keys = OFF")
            .execute(&mut *conn)
            .await
            .unwrap();
        migrator.run(&mut *conn).await.unwrap();
        sqlx::query("PRAGMA foreign_keys = ON")
            .execute(&mut *conn)
            .await
            .unwrap();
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
        assert_eq!(actual, expected);
    }

    #[tokio::test]
    async fn item_keys_backfill_in_creation_order_and_never_reuse_numbers() {
        let pool = pool_at(7).await;
        for sql in [
            "INSERT INTO goals (id, name, created_at) VALUES (1, 'Late goal', '2026-12-03T00:00:00Z'), (2, 'Tie goal', '2026-12-02T00:00:00Z')",
            "INSERT INTO projects (id, name, created_at) VALUES (1, 'Tie project', '2026-12-02T00:00:00Z')",
            "INSERT INTO tasks (id, name, created_at) VALUES (2, 'Tie task', '2026-12-02T00:00:00Z'), (1, 'Tie task, lower id', '2026-12-02T00:00:00Z'), (3, 'First task', '2026-12-01T00:00:00Z')",
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }
        migrate(&pool).await.unwrap();
        let keys = async || {
            let mut conn = pool.acquire().await.unwrap();
            let data = Data::load(&mut conn).await.unwrap();
            let mut keys = (data
                .goals
                .values()
                .map(|g| (g.key().to_string(), &g.item.name)))
            .chain(
                data.projects
                    .values()
                    .map(|p| (p.key().to_string(), &p.item.name)),
            )
            .chain(
                data.tasks
                    .values()
                    .map(|t| (t.key().to_string(), &t.item.name)),
            )
            .map(|(key, name)| format!("{key} {name}"))
            .collect::<Vec<_>>();
            keys.sort_by_key(|key| key[2..].split(' ').next().unwrap().parse::<i64>().unwrap());
            keys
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
        sqlx::query("INSERT INTO projects (name) VALUES ('New project')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM projects WHERE name = 'New project'")
            .execute(&pool)
            .await
            .unwrap();
        crate::writes::create(&pool, Kind::Task, json!({ "name": "After delete" }))
            .await
            .unwrap();
        let goal = crate::writes::create(&pool, Kind::Goal, json!({ "name": "Next goal" }))
            .await
            .unwrap();
        assert_eq!(goal["key"], "G-9");
        assert_eq!(keys().await[6..], ["T-8 After delete", "G-9 Next goal"]);

        let mut conn = pool.acquire().await.unwrap();
        let found = find_key(&mut conn, " g-8 ").await.unwrap();
        assert_eq!(
            (found.kind, found.id),
            (Kind::Task, 4),
            "any prefix, any case"
        );
        assert_eq!(
            find_key(&mut conn, "T-7").await.unwrap_err().1,
            "item T-7 not found"
        );
        assert_eq!(
            find_key(&mut conn, "T7").await.unwrap_err().1,
            "Invalid key 'T7'; expected a prefix and a number such as G-1, P-2 or T-3"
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

    #[tokio::test]
    async fn parentless_projects_migration_keeps_every_row_and_link() {
        let pool = pool_at(4).await;
        for sql in [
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
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }
        let before = dump(&pool).await;
        assert!(before.iter().all(|rows| rows != "[]"), "{before:?}");

        migrate_to(&pool, 8).await;
        assert_eq!(dump(&pool).await, before);
        let foreign_keys: bool = sqlx::query_scalar("PRAGMA foreign_keys")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(foreign_keys, "foreign keys are back on");
        let violations: i64 = sqlx::query_scalar("SELECT count(*) FROM pragma_foreign_key_check")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(violations, 0);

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
        for sql in [
            "INSERT INTO goals (id, name, status) VALUES (1, 'Draft goal', 'draft'), (2, 'Busy goal', 'in_progress')",
            "INSERT INTO routines (id, name, status, parent_goal_id) VALUES (1, 'Draft routine', 'draft', 2)",
            "INSERT INTO projects (id, name, status, parent_goal_id) VALUES (1, 'Todo project', 'todo', 1), (2, 'Draft project', 'draft', 1), (3, 'Busy project', 'in_progress', NULL)",
            "INSERT INTO tasks (id, name, status, parent_project_id) VALUES (1, 'Unpinned todo', 'todo', 1), (2, 'Done task', 'done', 1)",
            "INSERT INTO tasks (id, name, status, pinned, pinned_at) VALUES (3, 'Pinned todo', 'todo', 1, '2026-12-01T00:00:00Z')",
            "INSERT INTO comments (task_id, body) VALUES (1, 'kept')",
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }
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

        migrate(&pool).await.unwrap();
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
            "routines keep draft and their goal"
        );
        assert!(
            sqlx::query("INSERT INTO projects (name, status) VALUES ('x', 'draft')")
                .execute(&pool)
                .await
                .is_err(),
            "projects no longer allow draft"
        );
        assert_eq!(status(tasks_after), ["backlog", "done", "todo"]);
        let violations: i64 = sqlx::query_scalar("SELECT count(*) FROM pragma_foreign_key_check")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(violations, 0);

        // The number triggers survive the rebuild, and the new default is backlog.
        let task = crate::writes::create(&pool, Kind::Task, json!({ "name": "New" }))
            .await
            .unwrap();
        assert_eq!(
            (&task["key"], &task["status"]),
            (&json!("T-9"), &json!("backlog"))
        );
        let project = crate::writes::create(&pool, Kind::Project, json!({ "name": "New" }))
            .await
            .unwrap();
        assert_eq!(
            (&project["key"], &project["status"]),
            (&json!("P-10"), &json!("backlog"))
        );
        let goal = crate::writes::create(&pool, Kind::Goal, json!({ "name": "New" }))
            .await
            .unwrap();
        assert_eq!(
            (&goal["key"], &goal["status"]),
            (&json!("G-11"), &json!("backlog"))
        );
    }

    #[tokio::test]
    async fn parentless_projects_migration_refuses_to_run_with_foreign_keys_on() {
        let pool = pool_at(4).await;
        sqlx::query("INSERT INTO goals (id, name) VALUES (1, 'Goal')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO projects (id, name, parent_goal_id) VALUES (10, 'P', 1)")
            .execute(&pool)
            .await
            .unwrap();
        assert!(sqlx::migrate!().run(&pool).await.is_err());
        let projects: i64 = sqlx::query_scalar("SELECT count(*) FROM projects")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(projects, 1);
    }
}
