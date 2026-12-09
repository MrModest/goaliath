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

#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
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

#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
    pub color: String,
    #[sqlx(json)]
    pub labels: Vec<String>,
}

#[derive(FromRow, Serialize)]
pub struct Project {
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub item: Item,
    #[sqlx(flatten)]
    pub parent: Parents,
    #[serde(skip)]
    pub position: i64,
    #[sqlx(json)]
    pub labels: Vec<String>,
}

#[derive(FromRow, Serialize)]
pub struct Task {
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub item: Item,
    #[sqlx(flatten)]
    pub parent: Parents,
    #[serde(skip)]
    pub position: i64,
    pub deadline: Option<NaiveDate>,
    #[sqlx(json)]
    pub labels: Vec<String>,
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
    name: String,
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

/// Goals, projects and tasks with their `labels` (names, case-insensitive order).
fn labeled_select(kind: Kind) -> String {
    let table = kind.table();
    let column = kind.comment_column().unwrap();
    format!(
        "SELECT {table}.*, (
            SELECT json_group_array(labels.name ORDER BY labels.name)
            FROM item_labels JOIN labels ON labels.id = item_labels.label_id
            WHERE item_labels.{column} = {table}.id
        ) AS labels FROM {table}"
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
               FROM projects WHERE status NOT IN ('done', 'cancelled')
             UNION ALL
             SELECT 0, id, backlog_list_id, backlog_position, created_at
               FROM tasks WHERE status NOT IN ('done', 'cancelled')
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
