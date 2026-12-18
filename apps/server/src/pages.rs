use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::Days;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{FromRow, SqlitePool};

use crate::{
    db::{
        BacklogList, Data, Error, Item, Key, Kind, ParentRef, Project, Result, Routine, Step, Task,
        backlog_members, environments_in, key_number, open,
    },
    logic::{Progress, local_date, success},
};

fn extend(base: impl Serialize, extra: Value) -> Value {
    let mut value = json!(base);
    value
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    value
}

#[derive(Clone, Copy, Serialize)]
struct Crumb<'a> {
    #[serde(flatten)]
    reference: ParentRef,
    key: Key,
    name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<&'a str>,
}

impl Data {
    fn crumb(&self, reference: ParentRef) -> Crumb<'_> {
        let (key, name, color) = match reference.kind {
            Kind::Goal => {
                let goal = &self.goals[&reference.id];
                (
                    goal.key(),
                    goal.item.name.as_str(),
                    Some(goal.color.as_str()),
                )
            }
            Kind::Project => {
                let project = &self.projects[&reference.id];
                (project.key(), project.item.name.as_str(), None)
            }
            _ => unreachable!("parent is a goal or project"),
        };
        Crumb {
            reference,
            key,
            name,
            color,
        }
    }

    fn breadcrumb(&self, mut parent: Option<ParentRef>) -> Vec<Crumb<'_>> {
        let mut crumbs = Vec::new();
        while let Some(reference) = parent {
            crumbs.push(self.crumb(reference));
            parent = self
                .projects
                .get(&reference.id)
                .filter(|_| reference.kind == Kind::Project)
                .and_then(|p| p.parent.get());
        }
        crumbs.reverse();
        crumbs
    }

    fn own_spaces(&self, reference: ParentRef) -> &[String] {
        match reference.kind {
            Kind::Goal => &self.goals[&reference.id].spaces,
            Kind::Project => &self.projects[&reference.id].spaces,
            Kind::Task => &self.tasks[&reference.id].spaces,
            _ => &[],
        }
    }

    /// Spaces the ancestors from `parent` up set, each with the nearest ancestor that sets it.
    fn inherited_spaces(&self, parent: Option<ParentRef>) -> Vec<(&str, Crumb<'_>)> {
        let mut inherited = Vec::<(&str, Crumb)>::new();
        for crumb in self.breadcrumb(parent).into_iter().rev() {
            for space in self.own_spaces(crumb.reference) {
                if !inherited.iter().any(|(name, _)| name == space) {
                    inherited.push((space, crumb));
                }
            }
        }
        inherited
    }

    /// Own spaces plus every ancestor's, sorted case-insensitively. Space names are unique
    /// case-insensitively, so one space has one spelling everywhere.
    pub fn effective_spaces(&self, own: &[String], parent: Option<ParentRef>) -> Vec<String> {
        let mut spaces = own.to_vec();
        spaces.extend(
            self.inherited_spaces(parent)
                .into_iter()
                .map(|(name, _)| name.to_owned()),
        );
        spaces.sort_by_key(|name| name.to_lowercase());
        spaces.dedup();
        spaces
    }

    /// Whether `space` (any casing) is among the effective spaces; always true without a filter.
    pub fn in_space(&self, own: &[String], parent: Option<ParentRef>, space: Option<&str>) -> bool {
        space.is_none_or(|space| {
            let space = space.to_lowercase();
            (self.effective_spaces(own, parent).iter()).any(|name| name.to_lowercase() == space)
        })
    }

    fn under(&self, parent: Option<ParentRef>, ancestor: ParentRef) -> bool {
        self.breadcrumb(parent)
            .iter()
            .any(|crumb| crumb.reference == ancestor)
    }

    fn descendant_tasks(&self, ancestor: ParentRef) -> impl Iterator<Item = &Task> {
        self.tasks
            .values()
            .filter(move |task| self.under(task.parent.get(), ancestor))
    }

    fn progress(&self, ancestor: ParentRef) -> Progress {
        let mut progress = Progress::default();
        for task in self
            .descendant_tasks(ancestor)
            .filter(|task| task.item.status != "cancelled")
        {
            progress.total += 1;
            progress.done += usize::from(task.item.status == "done");
        }
        progress
    }

    fn task_properties(&self, task: &Task) -> Value {
        let steps = self.steps(task.item.id);
        let progress = Progress {
            done: steps.iter().filter(|step| !step_open(step)).count(),
            total: steps.len(),
        };
        let environment_ids = steps
            .iter()
            .flat_map(|step| step.environment_ids.iter().copied())
            .collect::<BTreeSet<_>>();
        let pinned_step_count = steps
            .iter()
            .filter(|step| step_open(step) && step.pin.pinned)
            .count();
        json!({ "progress": progress, "environment_ids": environment_ids, "pinned_step_count": pinned_step_count })
    }

    fn task_summary(&self, task: &Task) -> Value {
        let id = task.item.id;
        let step_statuses = self
            .steps(id)
            .iter()
            .map(|step| &step.status)
            .collect::<Vec<_>>();
        extend(
            self.task_properties(task),
            json!({
                "id": id, "key": task.key(), "name": task.item.name, "status": task.item.status,
                "pinned": task.item.pin.pinned, "deadline": task.deadline, "step_statuses": step_statuses, "labels": task.labels,
                "spaces": task.spaces, "effective_spaces": self.effective_spaces(&task.spaces, task.parent.get()),
                "comment_count": self.comment_counts.get(&id).copied().unwrap_or_default(),
                "updated_at": task.item.updated_at,
            }),
        )
    }

    fn routine_summary(&self, routine: &Routine) -> Value {
        json!({
            "id": routine.item.id, "name": routine.item.name, "status": routine.item.status,
            "pinned": routine.item.pin.pinned, "time": routine.time, "schedule_text": routine.schedule.text(),
            "scheduled_today": routine.schedule.scheduled(self.today), "streak": self.calendar(routine).streak(),
        })
    }

    /// Direct children in their shared manual order (ties: projects, tasks, routines, then id).
    fn children(&self, parent: ParentRef) -> Vec<Value> {
        let mut children = Vec::new();
        for project in self
            .projects
            .values()
            .filter(|project| project.parent.get() == Some(parent))
        {
            let item = &project.item;
            let reference = ParentRef {
                kind: Kind::Project,
                id: item.id,
            };
            children.push(((project.position, 0, item.id), json!({
                "kind": "project", "id": item.id, "key": project.key(), "name": item.name, "status": item.status,
                "pinned": item.pin.pinned, "labels": project.labels, "progress": self.progress(reference),
                "spaces": project.spaces, "effective_spaces": self.effective_spaces(&project.spaces, project.parent.get()),
                "children": self.children(reference),
            })));
        }
        for task in self
            .tasks
            .values()
            .filter(|task| task.parent.get() == Some(parent))
        {
            children.push((
                (task.position, 1, task.item.id),
                extend(self.task_summary(task), json!({ "kind": "task" })),
            ));
        }
        for routine in self
            .routines
            .values()
            .filter(|routine| routine.parent.get() == Some(parent))
        {
            children.push((
                (routine.position, 2, routine.item.id),
                extend(self.routine_summary(routine), json!({ "kind": "routine" })),
            ));
        }
        children.sort_by_key(|(key, _)| *key);
        children.into_iter().map(|(_, child)| child).collect()
    }

    fn pinned_projects(&self, goal_id: i64) -> Vec<&Project> {
        let root = ParentRef {
            kind: Kind::Goal,
            id: goal_id,
        };
        let mut projects = self
            .projects
            .values()
            .filter(|project| project.item.pin.pinned && self.under(project.parent.get(), root))
            .collect::<Vec<_>>();
        projects.sort_by_key(|project| &project.item.pin.pinned_at);
        projects
    }

    /// Pinned projects with no goal above them, in pinned order.
    fn pinned_goalless_projects(&self) -> Vec<&Project> {
        let mut projects = (self.projects.values())
            .filter(|p| {
                p.item.pin.pinned
                    && (self.breadcrumb(p.parent.get()).first())
                        .is_none_or(|crumb| crumb.reference.kind != Kind::Goal)
            })
            .collect::<Vec<_>>();
        projects.sort_by_key(|project| &project.item.pin.pinned_at);
        projects
    }

    fn focus_routines(&self) -> Vec<&Routine> {
        let mut routines = self
            .routines
            .values()
            .filter(|routine| routine.item.pin.pinned && routine.item.status == "building")
            .collect::<Vec<_>>();
        routines.sort_by_key(|routine| (routine.time.is_none(), &routine.time, routine.item.id));
        routines
    }

    fn focus_steps(&self, env: Option<i64>) -> impl Iterator<Item = (&Task, &Step)> {
        self.tasks
            .values()
            .filter(|task| open(&task.item.status))
            .flat_map(move |task| {
                self.steps(task.item.id)
                    .iter()
                    .filter(move |step| env.is_none_or(|id| step.environment_ids.contains(&id)))
                    .map(move |step| (task, step))
            })
    }
}

fn step_open(step: &Step) -> bool {
    matches!(step.status.as_str(), "todo" | "wip")
}

pub async fn detail(pool: &SqlitePool, kind: Kind, id: i64) -> Result<Value> {
    let data = snapshot(pool).await?;
    let reference = ParentRef { kind, id };
    let missing = || kind.missing(id);
    let links = if crate::links::KINDS.contains(&kind) {
        crate::links::of(&mut *pool.acquire().await?, reference).await?
    } else {
        Vec::new()
    };
    let spaces = |own: &[String], parent| {
        let inherited = (data.inherited_spaces(parent).into_iter())
            .map(|(name, from)| json!({ "name": name, "from": from }))
            .collect::<Vec<_>>();
        json!({ "effective_spaces": data.effective_spaces(own, parent), "inherited_spaces": inherited })
    };
    Ok(match kind {
        Kind::Goal => {
            let goal = data.goals.get(&id).ok_or_else(missing)?;
            extend(
                extend(goal, spaces(&goal.spaces, None)),
                json!({
                    "progress": data.progress(reference), "children": data.children(reference),
                    "links": links,
                }),
            )
        }
        Kind::Project => {
            let project = data.projects.get(&id).ok_or_else(missing)?;
            let pinned_step_count = data
                .descendant_tasks(reference)
                .flat_map(|task| data.steps(task.item.id))
                .filter(|step| step_open(step) && step.pin.pinned)
                .count();
            extend(
                extend(project, spaces(&project.spaces, project.parent.get())),
                json!({
                    "breadcrumb": data.breadcrumb(project.parent.get()), "progress": data.progress(reference),
                    "pinned_step_count": pinned_step_count, "children": data.children(reference),
                    "links": links,
                }),
            )
        }
        Kind::Task => {
            let task = data.tasks.get(&id).ok_or_else(missing)?;
            extend(
                extend(
                    extend(task, data.task_properties(task)),
                    spaces(&task.spaces, task.parent.get()),
                ),
                json!({
                    "breadcrumb": data.breadcrumb(task.parent.get()), "steps": data.steps(id),
                    "links": links,
                }),
            )
        }
        Kind::Routine => {
            let routine = data.routines.get(&id).ok_or_else(missing)?;
            let calendar = data.calendar(routine);
            let days = calendar.five_weeks();
            let (done_5w, success_rate) = success(&days);
            extend(
                routine,
                json!({
                    "breadcrumb": data.breadcrumb(routine.parent.get()), "schedule_text": routine.schedule.text(),
                    "effective_spaces": data.effective_spaces(&[], routine.parent.get()),
                    "scheduled_today": routine.schedule.scheduled(data.today), "streak": calendar.streak(),
                    "success_rate": success_rate, "done_5w": done_5w, "days": days,
                }),
            )
        }
        _ => return Err(Error::invalid("Invalid item kind")),
    })
}

async fn snapshot(pool: &SqlitePool) -> Result<Data> {
    let mut tx = pool.begin().await?;
    Data::load(&mut tx).await
}

pub async fn goals(pool: &SqlitePool) -> Result<Value> {
    let data = snapshot(pool).await?;
    let groups = ["in_progress", "formalized", "backlog", "paused", "blocked", "done", "cancelled"]
        .into_iter().filter_map(|status| {
            let goals = data.goals.values().filter(|goal| goal.item.status == status).map(|goal| {
                let id = goal.item.id;
                let root = ParentRef { kind: Kind::Goal, id };
                let mut last_activity = goal.item.updated_at.as_str();
                let mut projects = 0;
                let mut routines = 0;
                let mut tasks = 0;
                for project in data.projects.values().filter(|p| data.under(p.parent.get(), root)) {
                    projects += 1;
                    last_activity = last_activity.max(&project.item.updated_at);
                }
                for routine in data.routines.values().filter(|r| data.under(r.parent.get(), root)) {
                    routines += 1;
                    last_activity = last_activity.max(&routine.item.updated_at);
                    if let Some(ticks) = data.ticks.get(&routine.item.id) {
                        for stamp in ticks.values().filter_map(|tick| tick.ticked_at.as_deref()) {
                            last_activity = last_activity.max(stamp);
                        }
                    }
                }
                for task in data.descendant_tasks(root) {
                    tasks += 1;
                    last_activity = last_activity.max(&task.item.updated_at);
                    for step in data.steps(task.item.id) {
                        last_activity = last_activity.max(&step.updated_at);
                    }
                }
                let pinned_projects = data.pinned_projects(id).iter()
                    .map(|p| json!({ "id": p.item.id, "key": p.key(), "name": p.item.name })).collect::<Vec<_>>();
                json!({
                    "id": id, "key": goal.key(), "name": goal.item.name, "color": goal.color, "status": status, "pinned": goal.item.pin.pinned,
                    "labels": goal.labels, "spaces": goal.spaces, "effective_spaces": goal.spaces,
                    "progress": data.progress(root), "contents": { "projects": projects, "routines": routines, "tasks": tasks },
                    "last_activity": last_activity, "pinned_projects": pinned_projects,
                })
            }).collect::<Vec<_>>();
            (!goals.is_empty()).then(|| json!({ "status": status, "goals": goals }))
        }).collect::<Vec<_>>();
    let no_goal = (data.projects.values())
        .filter(|project| project.parent.get().is_none())
        .map(|project| {
            let item = &project.item;
            json!({
                "id": item.id, "key": project.key(), "name": item.name, "status": item.status, "pinned": item.pin.pinned,
                "labels": project.labels, "progress": data.progress(ParentRef { kind: Kind::Project, id: item.id }),
                "spaces": project.spaces, "effective_spaces": project.spaces,
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({ "groups": groups, "no_goal": no_goal }))
}

pub async fn routines(pool: &SqlitePool) -> Result<Value> {
    let data = snapshot(pool).await?;
    let groups = ["building", "draft", "paused", "accomplished", "failed"]
        .into_iter().filter_map(|status| {
            let routines = data.routines.values().filter(|routine| routine.item.status == status)
                .map(|routine| extend(data.routine_summary(routine), json!({
                    "breadcrumb": data.breadcrumb(routine.parent.get()), "week": data.calendar(routine).week(),
                }))).collect::<Vec<_>>();
            (!routines.is_empty()).then(|| json!({ "status": status, "routines": routines }))
        }).collect::<Vec<_>>();
    Ok(json!({ "today": data.today, "groups": groups }))
}

fn picker_option(item: &Item, key: Key, breadcrumb: &[Crumb<'_>]) -> Value {
    json!({ "id": item.id, "key": key, "name": item.name, "status": item.status, "breadcrumb": breadcrumb })
}

pub async fn projects(pool: &SqlitePool) -> Result<Value> {
    let data = snapshot(pool).await?;
    let mut projects = data
        .projects
        .values()
        .map(|project| {
            let breadcrumb = data.breadcrumb(project.parent.get());
            (project, breadcrumb)
        })
        .collect::<Vec<_>>();
    projects.sort_by(|(a, a_crumbs), (b, b_crumbs)| {
        a_crumbs
            .iter()
            .map(|crumb| crumb.name)
            .cmp(b_crumbs.iter().map(|crumb| crumb.name))
            .then_with(|| a.item.name.cmp(&b.item.name))
    });
    Ok(json!(
        projects
            .iter()
            .map(|(p, path)| picker_option(&p.item, p.key(), path))
            .collect::<Vec<_>>()
    ))
}

pub struct ParentSearch {
    pub q: String,
    pub kinds: Option<String>,
    pub exclude_project: Option<i64>,
    pub limit: Option<usize>,
}

#[derive(FromRow, Serialize)]
struct ParentOption {
    kind: String,
    id: i64,
    key: String,
    name: String,
    color: Option<String>,
    path: String,
}

pub async fn search_parents(pool: &SqlitePool, search: ParentSearch) -> Result<Value> {
    let kinds = search.kinds.as_deref().unwrap_or("goal,project");
    let kinds = kinds.split(',').map(str::trim).collect::<Vec<_>>();
    if kinds
        .iter()
        .any(|kind| !matches!(*kind, "goal" | "project" | "task"))
    {
        return Err(Error::invalid(
            "kinds must be a comma-separated list of goal, project and task",
        ));
    }

    let parents = sqlx::query_as::<_, ParentOption>(
        "WITH RECURSIVE parents(kind, id, key, name, color, path) AS (
            SELECT 'goal', id, 'G-' || number, name, color, '' FROM goals
            UNION ALL
            SELECT 'project', id, 'P-' || number, name, NULL, '' FROM projects
            WHERE parent_goal_id IS NULL AND parent_project_id IS NULL AND id IS NOT ?1
            UNION ALL
            SELECT 'project', p.id, 'P-' || p.number, p.name, NULL,
                CASE WHEN a.path = '' THEN a.name ELSE a.path || ' › ' || a.name END
            FROM parents a JOIN projects p ON
                (a.kind = 'goal' AND p.parent_goal_id = a.id)
                OR (a.kind = 'project' AND p.parent_project_id = a.id)
            WHERE p.id IS NOT ?1
        )
        SELECT * FROM parents
        UNION ALL
        SELECT 'task', t.id, 'T-' || t.number, t.name, NULL,
            CASE WHEN a.path = '' THEN a.name ELSE a.path || ' › ' || a.name END
        FROM tasks t JOIN parents a ON
            (a.kind = 'goal' AND t.parent_goal_id = a.id)
            OR (a.kind = 'project' AND t.parent_project_id = a.id)
        UNION ALL
        SELECT 'task', id, 'T-' || number, name, NULL, '' FROM tasks
        WHERE parent_goal_id IS NULL AND parent_project_id IS NULL",
    )
    .bind(search.exclude_project)
    .fetch_all(pool)
    .await?;

    let q = search.q.to_lowercase();
    let number = key_number(q.trim()).map(|n| format!("-{n}"));
    let mut matches = parents
        .into_iter()
        .filter(|parent| kinds.contains(&parent.kind.as_str()))
        .filter_map(|parent| {
            let exact = number
                .as_ref()
                .is_some_and(|n| parent.key.ends_with(n.as_str()));
            let name = parent.name.to_lowercase();
            let prefix = name.starts_with(&q);
            (exact || prefix || name.contains(&q) || parent.path.to_lowercase().contains(&q)).then(
                || {
                    let kind = ["goal", "project", "task"]
                        .iter()
                        .position(|k| *k == parent.kind);
                    let rank = (!exact, !prefix, kind, name, parent.id);
                    (rank, parent)
                },
            )
        })
        .collect::<Vec<_>>();
    matches.sort_unstable_by(|(a, _), (b, _)| a.cmp(b));
    let items = matches
        .into_iter()
        .take(search.limit.unwrap_or(20))
        .map(|(_, parent)| parent)
        .collect::<Vec<_>>();
    Ok(json!({ "items": items }))
}

fn like_escape(q: &str) -> String {
    q.replace('!', "!!").replace('%', "!%").replace('_', "!_")
}

/// Labels in use whose name contains `q` (case-insensitive): prefix matches first, then by usage.
pub async fn search_labels(pool: &SqlitePool, q: &str, limit: Option<i64>) -> Result<Value> {
    search_tags(pool, "labels", q, limit).await
}

/// Spaces in use, ranked like labels. `count` is the items that set the space themselves.
pub async fn search_spaces(pool: &SqlitePool, q: &str, limit: Option<i64>) -> Result<Value> {
    search_tags(pool, "spaces", q, limit).await
}

async fn search_tags(pool: &SqlitePool, table: &str, q: &str, limit: Option<i64>) -> Result<Value> {
    let escaped = like_escape(q.trim());
    let tag_id = if table == "spaces" {
        "space_id"
    } else {
        "label_id"
    };
    let labels = sqlx::query_as::<_, (String, i64)>(&format!(
        "SELECT {table}.name, count(*) AS uses FROM {table}
         JOIN item_{table} ON item_{table}.{tag_id} = {table}.id
         WHERE {table}.name LIKE ?1 ESCAPE '!'
         GROUP BY {table}.id
         ORDER BY {table}.name LIKE ?2 ESCAPE '!' DESC, uses DESC, {table}.name
         LIMIT ?3"
    ))
    .bind(format!("%{escaped}%"))
    .bind(format!("{escaped}%"))
    .bind(limit.unwrap_or(20))
    .fetch_all(pool)
    .await?;
    Ok(json!(
        labels
            .into_iter()
            .map(|(name, count)| json!({ "name": name, "count": count }))
            .collect::<Vec<_>>()
    ))
}

/// Every space in use with `count` (items that set it themselves) and `inherited_count` (items
/// that only inherit it), most used first.
pub async fn spaces(pool: &SqlitePool) -> Result<Value> {
    let data = snapshot(pool).await?;
    let mut counts = BTreeMap::<String, (usize, usize)>::new();
    let items = (data.goals.values().map(|g| (&g.spaces, None)))
        .chain(data.projects.values().map(|p| (&p.spaces, p.parent.get())))
        .chain(data.tasks.values().map(|t| (&t.spaces, t.parent.get())));
    for (own, parent) in items {
        for name in data.effective_spaces(own, parent) {
            let (count, inherited) = counts.entry(name.clone()).or_default();
            if own.contains(&name) {
                *count += 1;
            } else {
                *inherited += 1;
            }
        }
    }
    let mut counts = counts.into_iter().collect::<Vec<_>>();
    counts.sort_by_key(|(name, (count, _))| (std::cmp::Reverse(*count), name.to_lowercase()));
    Ok(json!(
        counts
            .into_iter()
            .map(|(name, (count, inherited))| json!({ "name": name, "count": count, "inherited_count": inherited }))
            .collect::<Vec<_>>()
    ))
}

pub async fn search_tasks(pool: &SqlitePool, q: &str, space: Option<&str>) -> Result<Value> {
    let mut tx = pool.begin().await?;
    let escaped = like_escape(q);
    let ids = sqlx::query_scalar::<_, i64>(
        "SELECT id FROM tasks WHERE status NOT IN ('done', 'cancelled')
         AND (name LIKE ?1 ESCAPE '!' OR number = ?2)
         ORDER BY number = ?2 DESC, updated_at DESC, id DESC",
    )
    .bind(format!("%{escaped}%"))
    .bind(key_number(q.trim()))
    .fetch_all(&mut *tx)
    .await?;
    let data = Data::load(&mut tx).await?;
    Ok(json!(
        (ids.iter().map(|id| &data.tasks[id]))
            .filter(|task| data.in_space(&task.spaces, task.parent.get(), space))
            .take(20)
            .map(|task| picker_option(&task.item, task.key(), &data.breadcrumb(task.parent.get())))
            .collect::<Vec<_>>()
    ))
}

/// Tasks and projects in every status, newest update first.
pub async fn all_items(pool: &SqlitePool) -> Result<Value> {
    let data = snapshot(pool).await?;
    let projects = data.projects.values().map(|p| {
        (
            Kind::Project,
            &p.item,
            p.key(),
            p.parent.get(),
            &p.labels,
            &p.spaces,
        )
    });
    let tasks = data.tasks.values().map(|t| {
        (
            Kind::Task,
            &t.item,
            t.key(),
            t.parent.get(),
            &t.labels,
            &t.spaces,
        )
    });
    let mut items = projects.chain(tasks).collect::<Vec<_>>();
    items.sort_unstable_by_key(|(kind, item, ..)| {
        (
            std::cmp::Reverse(item.updated_at.as_str()),
            kind.name(),
            item.id,
        )
    });
    let rows = items
        .into_iter()
        .map(|(kind, item, key, parent, labels, spaces)| {
            json!({
                "kind": kind, "id": item.id, "key": key, "name": item.name, "status": item.status,
                "pinned": item.pin.pinned, "breadcrumb": data.breadcrumb(parent), "labels": labels,
                "spaces": spaces, "effective_spaces": data.effective_spaces(spaces, parent),
            })
        })
        .collect::<Vec<_>>();
    Ok(json!(rows))
}

/// Backlog rows, only those whose effective spaces include `space` when given.
pub async fn backlog(pool: &SqlitePool, space: Option<&str>) -> Result<Value> {
    let mut tx = pool.begin().await?;
    let data = Data::load(&mut tx).await?;
    let mut sections = HashMap::<_, Vec<Value>>::new();
    for member in backlog_members(&mut tx).await? {
        let (item, key, parent, labels, spaces) = match member.kind {
            Kind::Project => {
                let project = &data.projects[&member.id];
                (
                    &project.item,
                    project.key(),
                    project.parent.get(),
                    &project.labels,
                    &project.spaces,
                )
            }
            Kind::Task => {
                let task = &data.tasks[&member.id];
                let parent = task.parent.get();
                (&task.item, task.key(), parent, &task.labels, &task.spaces)
            }
            _ => unreachable!(),
        };
        if !data.in_space(spaces, parent, space) {
            continue;
        }
        sections.entry(member.list_id).or_default().push(json!({
            "kind": member.kind, "id": item.id, "key": key, "name": item.name, "status": item.status,
            "pinned": item.pin.pinned, "breadcrumb": data.breadcrumb(parent), "labels": labels,
            "spaces": spaces, "effective_spaces": data.effective_spaces(spaces, parent),
        }));
    }
    let lists =
        sqlx::query_as::<_, BacklogList>("SELECT * FROM backlog_lists ORDER BY position, id")
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .map(|list| {
                let items = sections.remove(&Some(list.id)).unwrap_or_default();
                extend(list, json!({ "items": items }))
            })
            .collect::<Vec<_>>();
    Ok(json!({ "general": sections.remove(&None).unwrap_or_default(), "lists": lists }))
}

pub async fn sidebar(pool: &SqlitePool) -> Result<Value> {
    let mut tx = pool.begin().await?;
    let data = Data::load(&mut tx).await?;
    let mut environment_counts = HashMap::<_, usize>::new();
    let mut focus = 0;
    for (_, step) in data.focus_steps(None).filter(|(_, step)| step_open(step)) {
        if step.pin.pinned || step.due.is_some_and(|date| date <= data.today) {
            focus += 1;
            for &id in &step.environment_ids {
                *environment_counts.entry(id).or_default() += 1;
            }
        }
    }
    focus += data
        .focus_routines()
        .into_iter()
        .filter(|r| data.calendar(r).day(data.today).value == "pending")
        .count();
    let pinned = data.goals.values().filter_map(|goal| {
        let id = goal.item.id;
        let projects = data.pinned_projects(id);
        (goal.item.pin.pinned || !projects.is_empty()).then(|| json!({
            "goal": {
                "id": id, "key": goal.key(), "name": goal.item.name, "color": goal.color, "pinned": goal.item.pin.pinned,
                "progress": data.progress(ParentRef { kind: Kind::Goal, id }),
            },
            "projects": projects.iter().map(|p| json!({
                "id": p.item.id, "key": p.key(), "name": p.item.name,
                "progress": data.progress(ParentRef { kind: Kind::Project, id: p.item.id }),
            })).collect::<Vec<_>>(),
        }))
    }).collect::<Vec<_>>();
    let pinned_projects = (data.pinned_goalless_projects().iter())
        .map(|p| {
            json!({
                "id": p.item.id, "key": p.key(), "name": p.item.name,
                "progress": data.progress(ParentRef { kind: Kind::Project, id: p.item.id }),
            })
        })
        .collect::<Vec<_>>();
    let environments = environments_in(&mut tx)
        .await?
        .into_iter()
        .map(|env| {
            let count = environment_counts.get(&env.id).copied().unwrap_or_default();
            extend(env, json!({ "count": count }))
        })
        .collect::<Vec<_>>();
    Ok(json!({
        "today": data.today,
        "counts": {
            "focus": focus, "board": data.tasks.values().filter(|t| t.item.pin.pinned && open(&t.item.status)).count(),
            "goals": data.goals.values().filter(|g| open(&g.item.status)).count(),
            "routines": data.routines.values().filter(|r| r.item.status == "building").count(),
            "backlog": backlog_members(&mut tx).await?.len(),
        },
        "pinned": pinned, "pinned_projects": pinned_projects, "environments": environments,
    }))
}

pub async fn focus(
    pool: &SqlitePool,
    env: Option<i64>,
    show_done: bool,
    compact: bool,
) -> Result<Value> {
    let data = snapshot(pool).await?;
    let mut due = Vec::new();
    let mut pinned = Vec::new();
    let mut coming_up = Vec::new();
    let (mut overdue, mut due_today, mut pinned_count) = (0, 0, 0);
    for (task, step) in data.focus_steps(env) {
        let open = step_open(step);
        if !(open || show_done && local_date(&step.updated_at) == data.today) {
            continue;
        }
        if let Some(date) = step.due.filter(|date| *date <= data.today) {
            overdue += usize::from(open && date < data.today);
            due_today += usize::from(open && date == data.today);
            due.push((task, step));
        } else if step.pin.pinned {
            pinned_count += usize::from(open);
            pinned.push((task, step));
        }
        if !compact
            && open
            && step
                .due
                .is_some_and(|date| date > data.today && date <= data.today + Days::new(30))
        {
            coming_up.push((task, step));
        }
    }
    let scheduled = data.focus_routines();
    let mut routine_count = 0;
    let mut routine_groups = Vec::<(ParentRef, Vec<Value>)>::new();
    for routine in scheduled
        .iter()
        .filter(|r| r.schedule.scheduled(data.today))
    {
        routine_count += 1;
        let parent = routine.parent.get().unwrap();
        let summary = if compact {
            json!({
                "id": routine.item.id, "name": routine.item.name, "status": routine.item.status,
                "today": data.calendar(routine).day(data.today).value,
            })
        } else {
            data.routine_summary(routine)
        };
        if let Some((_, group)) = routine_groups
            .iter_mut()
            .find(|(reference, _)| *reference == parent)
        {
            group.push(summary);
        } else {
            routine_groups.push((parent, vec![summary]));
        }
    }
    let routines = routine_groups
        .into_iter()
        .map(|(parent, routines)| {
            let (status, ancestor) = if parent.kind == Kind::Goal {
                (&data.goals[&parent.id].item.status, None)
            } else {
                let project = &data.projects[&parent.id];
                (&project.item.status, project.parent.get())
            };
            let parent = extend(data.crumb(parent), json!({ "status": status }));
            if compact {
                json!({ "parent": parent, "routines": routines })
            } else {
                json!({ "parent": parent, "breadcrumb": data.breadcrumb(ancestor), "routines": routines })
            }
        })
        .collect::<Vec<_>>();
    let sections = json!({
        "due": focus_groups(&data, due, |step| step.due, compact),
        "pinned": focus_groups(&data, pinned, |step| step.pin.pinned_at.clone(), compact),
        "routines": routines,
    });
    if compact {
        return Ok(sections);
    }
    coming_up.sort_by_key(|(_, step)| (step.due, step.id));
    let coming_up = coming_up
        .iter()
        .map(|(task, step)| {
            extend(
                step,
                json!({
                    "task": { "id": task.item.id, "key": task.key(), "name": task.item.name },
                }),
            )
        })
        .collect::<Vec<_>>();

    let rail_routines = scheduled
        .iter()
        .map(|r| {
            json!({
                "id": r.item.id, "name": r.item.name, "scheduled_today": r.schedule.scheduled(data.today), "week": data.calendar(r).week(),
            })
        })
        .collect::<Vec<_>>();
    Ok(extend(
        sections,
        json!({
            "today": data.today, "counts": { "overdue": overdue, "due_today": due_today, "routines": routine_count, "pinned": pinned_count },
            "rail": { "routines": rail_routines, "coming_up": coming_up },
        }),
    ))
}

fn focus_groups<K: Ord>(
    data: &Data,
    rows: Vec<(&Task, &Step)>,
    sort_key: impl Fn(&Step) -> K,
    compact: bool,
) -> Vec<Value> {
    let mut groups = Vec::<(&Task, Vec<&Step>)>::new();
    for (task, step) in rows {
        if let Some((_, steps)) = groups.last_mut().filter(|(t, _)| t.item.id == task.item.id) {
            steps.push(step);
        } else {
            groups.push((task, vec![step]));
        }
    }
    groups.sort_by_cached_key(|(_, steps)| steps.iter().map(|step| sort_key(step)).min());
    groups.into_iter().map(|(task, steps)| {
        if compact {
            return json!({
                "task": {
                    "id": task.item.id, "key": task.key(), "name": task.item.name, "status": task.item.status,
                    "deadline": task.deadline,
                },
                "steps": steps.into_iter().map(|step| json!({
                    "id": step.id, "text": step.text, "status": step.status, "due": step.due,
                })).collect::<Vec<_>>(),
            });
        }
        json!({
        "task": data.task_summary(task), "breadcrumb": data.breadcrumb(task.parent.get()),
        "steps": steps.into_iter().map(|step| extend(step, json!({
            "pin_age_days": step.pin.pinned_at.as_deref().map(|stamp| (data.today - local_date(stamp)).num_days()),
        }))).collect::<Vec<_>>(),
        })
    }).collect()
}

pub async fn board(
    pool: &SqlitePool,
    pinned: bool,
    goals: &BTreeSet<i64>,
    space: Option<&str>,
) -> Result<Value> {
    let data = snapshot(pool).await?;
    let mut tasks = data
        .tasks
        .values()
        .filter(|task| {
            (!pinned || task.item.pin.pinned)
                && (goals.is_empty()
                    || data
                        .breadcrumb(task.parent.get())
                        .first()
                        .is_some_and(|crumb| {
                            crumb.reference.kind == Kind::Goal
                                && goals.contains(&crumb.reference.id)
                        }))
                && data.in_space(&task.spaces, task.parent.get(), space)
                && (open(&task.item.status)
                    || local_date(&task.item.updated_at) >= data.today - Days::new(6))
        })
        .collect::<Vec<_>>();
    tasks.sort_by_key(|task| (&task.item.pin.pinned_at, task.item.id));
    let columns = [
        ("todo", &["backlog", "todo"][..]), ("in_progress", &["in_progress"][..]),
        ("paused_blocked", &["paused", "blocked"][..]), ("done_cancelled", &["done", "cancelled"][..]),
    ].into_iter().map(|(id, statuses)| {
        let mut items: Vec<Value> = Vec::new();
        let mut wrappers = HashMap::new();
        let mut task_count = 0;
        for task in tasks.iter().copied().filter(|task| statuses.contains(&task.item.status.as_str())) {
            task_count += 1;
            let summary = data.task_summary(task);
            if let Some(parent) = task.parent.get().filter(|p| p.kind == Kind::Project) {
                let index = *wrappers.entry(parent.id).or_insert_with(|| {
                    let project = &data.projects[&parent.id];
                    items.push(json!({
                        "kind": "project",
                        "project": {
                            "id": parent.id, "key": project.key(), "name": project.item.name, "status": project.item.status, "labels": project.labels,
                            "spaces": project.spaces, "effective_spaces": data.effective_spaces(&project.spaces, project.parent.get()),
                        },
                        "breadcrumb": data.breadcrumb(project.parent.get()), "tasks": [],
                    }));
                    items.len() - 1
                });
                items[index]["tasks"].as_array_mut().unwrap().push(summary);
            } else {
                items.push(json!({ "kind": "task", "task": summary, "breadcrumb": data.breadcrumb(task.parent.get()) }));
            }
        }
        json!({ "id": id, "task_count": task_count, "items": items })
    }).collect::<Vec<_>>();
    Ok(json!({ "today": data.today, "columns": columns }))
}
