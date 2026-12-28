use std::collections::{BTreeSet, HashMap};

use chrono::Days;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{FromRow, SqlitePool};

use crate::{
    db::{
        BACKLOG_LIST_SELECT, BacklogList, Data, Kind, Result, Routine, Step, Ticket, TicketRef,
        backlog_members, environments_in, key_sql, open, parse_key, realm_filter,
    },
    logic::{Progress, local_date, success},
};

fn extend(base: impl Serialize, extra: Value) -> Value {
    let mut value = json!(base);
    let Value::Object(extra) = extra else {
        unreachable!("extension must be an object");
    };
    value.as_object_mut().unwrap().extend(extra);
    value
}

/// A ticket reference in the API: `{kind, key, name}`.
#[derive(Clone, Copy, Serialize)]
struct Crumb<'a> {
    kind: Kind,
    #[serde(skip)]
    id: &'a str,
    key: &'a str,
    name: &'a str,
}

impl<'a> Crumb<'a> {
    fn of(ticket: &'a Ticket) -> Self {
        Crumb {
            kind: ticket.kind,
            id: &ticket.id,
            key: &ticket.key,
            name: &ticket.name,
        }
    }
}

impl Data {
    fn ticket(&self, reference: &TicketRef) -> Option<&Ticket> {
        self.get(reference.kind, &reference.id)
    }

    /// Ancestors from the root down to `parent`, whatever their types.
    fn breadcrumb(&self, mut parent: Option<TicketRef>) -> Vec<Crumb<'_>> {
        let mut crumbs = Vec::<Crumb>::new();
        while let Some(ticket) = parent.as_ref().and_then(|p| self.ticket(p)) {
            // The server refuses cycles; this only guards against raw SQL.
            if crumbs.iter().any(|crumb| crumb.id == ticket.id) {
                break;
            }
            crumbs.push(Crumb::of(ticket));
            parent = ticket.parent.get();
        }
        crumbs.reverse();
        crumbs
    }

    /// Spaces the ancestors from `parent` up set, each with the nearest ancestor that sets it.
    fn inherited_spaces(&self, parent: Option<TicketRef>) -> Vec<(&str, Crumb<'_>)> {
        let mut inherited = Vec::<(&str, Crumb)>::new();
        for crumb in self.breadcrumb(parent).into_iter().rev() {
            let own = self
                .get(crumb.kind, crumb.id)
                .map_or(&[][..], |t| &t.spaces);
            for space in own {
                if !inherited.iter().any(|(name, _)| name == space) {
                    inherited.push((space, crumb));
                }
            }
        }
        inherited
    }

    /// Own spaces plus every ancestor's, sorted case-insensitively. Space names are unique
    /// case-insensitively, so one space has one spelling everywhere.
    pub fn effective_spaces(&self, own: &[String], parent: Option<TicketRef>) -> Vec<String> {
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

    fn ticket_spaces(&self, ticket: &Ticket) -> Vec<String> {
        self.effective_spaces(&ticket.spaces, ticket.parent.get())
    }

    /// Whether `space` (any casing) is among the effective spaces; always true without a filter.
    pub fn in_space(&self, ticket: &Ticket, space: Option<&str>) -> bool {
        space.is_none_or(|space| {
            let space = space.to_lowercase();
            (self.ticket_spaces(ticket).iter()).any(|name| name.to_lowercase() == space)
        })
    }

    fn under(&self, parent: Option<TicketRef>, ancestor: &str) -> bool {
        self.breadcrumb(parent)
            .iter()
            .any(|crumb| crumb.id == ancestor)
    }

    fn descendant_tasks(&self, ancestor: &str) -> impl Iterator<Item = &Ticket> {
        self.tasks
            .values()
            .filter(move |task| self.under(task.parent.get(), ancestor))
    }

    fn progress(&self, id: &str) -> Progress {
        self.rollup(id).progress
    }

    /// Progress and pinned steps roll up the task's subtree; environments are its own steps'.
    fn task_properties(&self, task: &Ticket) -> Value {
        let rollup = self.rollup(&task.id);
        let environment_ids = (self.steps(&task.id).iter())
            .flat_map(|step| step.environment_ids.iter())
            .collect::<BTreeSet<_>>();
        json!({
            "progress": rollup.progress, "environment_ids": environment_ids,
            "pinned_step_count": rollup.pinned_steps,
        })
    }

    fn task_summary(&self, task: &Ticket) -> Value {
        let step_statuses = self
            .steps(&task.id)
            .iter()
            .map(|step| &step.status)
            .collect::<Vec<_>>();
        extend(
            self.task_properties(task),
            json!({
                "kind": "task", "key": task.key, "name": task.name, "status": task.status,
                "pinned": task.pin.pinned, "deadline": task.deadline, "step_statuses": step_statuses, "labels": task.labels,
                "spaces": task.spaces, "effective_spaces": self.ticket_spaces(task),
                "comment_count": self.comment_counts.get(&task.id).copied().unwrap_or_default(),
                "updated_at": task.updated_at,
            }),
        )
    }

    fn routine_summary(&self, routine: &Routine) -> Value {
        json!({
            "kind": "routine", "key": routine.key, "name": routine.name, "status": routine.status,
            "pinned": routine.pin.pinned, "time": routine.time, "schedule_text": routine.schedule.text(),
            "scheduled_today": routine.schedule.scheduled(self.today), "streak": self.calendar(routine).streak(),
            "labels": routine.labels, "spaces": routine.spaces, "effective_spaces": self.ticket_spaces(routine),
        })
    }

    /// Direct children in their shared manual order (ties: goals, tasks, routines, then id). A
    /// task carries its own children, at any depth.
    fn children(&self, parent: &str) -> Vec<Value> {
        let mut by_parent = HashMap::<&str, Vec<&Ticket>>::new();
        for ticket in self
            .goals
            .values()
            .chain(self.tasks.values())
            .chain(self.routines.values().map(|r| &**r))
        {
            if let Some(parent) = ticket.parent.parent_id.as_deref() {
                by_parent.entry(parent).or_default().push(ticket);
            }
        }
        for children in by_parent.values_mut() {
            children.sort_by_key(|ticket| {
                let kind_order = match ticket.kind {
                    Kind::Goal => 0,
                    Kind::Task => 1,
                    _ => 2,
                };
                (ticket.position, kind_order, &ticket.id)
            });
        }
        self.children_below(parent, &mut by_parent)
    }

    fn children_below<'a>(
        &'a self,
        parent: &str,
        by_parent: &mut HashMap<&'a str, Vec<&'a Ticket>>,
    ) -> Vec<Value> {
        by_parent
            .remove(parent)
            .unwrap_or_default()
            .into_iter()
            .map(|ticket| {
                if let Some(routine) = self.routines.get(&ticket.id) {
                    return self.routine_summary(routine);
                }
                if ticket.kind == Kind::Goal {
                    return extend(
                        Crumb::of(ticket),
                        json!({
                            "status": ticket.status, "pinned": ticket.pin.pinned,
                            "progress": self.progress(&ticket.id), "spaces": ticket.spaces,
                            "effective_spaces": self.ticket_spaces(ticket),
                        }),
                    );
                }
                // Removing each parent's entry also bounds cycles introduced by raw SQL.
                let below = self.children_below(&ticket.id, by_parent);
                let mut summary = self.task_summary(ticket);
                summary["children"] = Value::Array(below);
                summary
            })
            .collect()
    }

    fn focus_routines(&self) -> Vec<&Routine> {
        let mut routines = self
            .routines
            .values()
            .filter(|routine| routine.pin.pinned && routine.status == "building")
            .collect::<Vec<_>>();
        routines.sort_by_key(|routine| (routine.time.is_none(), &routine.time, &routine.id));
        routines
    }

    fn focus_steps<'a>(
        &'a self,
        env: Option<&'a str>,
    ) -> impl Iterator<Item = (&'a Ticket, &'a Step)> {
        self.tasks
            .values()
            .filter(|task| open(&task.status))
            .flat_map(move |task| {
                self.steps(&task.id)
                    .iter()
                    .filter(move |step| {
                        env.is_none_or(|id| step.environment_ids.iter().any(|e| e == id))
                    })
                    .map(move |step| (task, step))
            })
    }
}

fn step_open(step: &Step) -> bool {
    matches!(step.status.as_str(), "todo" | "wip")
}

pub async fn detail(pool: &SqlitePool, ticket: &TicketRef) -> Result<Value> {
    let data = snapshot(pool, None).await?;
    let id = ticket.id.as_str();
    let missing = || ticket.kind.missing(id);
    let links = crate::links::of(&mut *pool.acquire().await?, id).await?;
    let spaces = |own: &Ticket| {
        let inherited = (data.inherited_spaces(own.parent.get()).into_iter())
            .map(|(name, from)| json!({ "name": name, "from": from }))
            .collect::<Vec<_>>();
        json!({
            "effective_spaces": data.ticket_spaces(own), "inherited_spaces": inherited,
            "breadcrumb": data.breadcrumb(own.parent.get()), "links": links,
        })
    };
    let mut detail = match ticket.kind {
        Kind::Goal => {
            let goal = data.goals.get(id).ok_or_else(missing)?;
            extend(
                extend(goal, spaces(goal)),
                json!({ "progress": data.progress(id) }),
            )
        }
        Kind::Task => {
            let task = data.tasks.get(id).ok_or_else(missing)?;
            extend(
                extend(extend(task, data.task_properties(task)), spaces(task)),
                json!({ "steps": data.steps(id) }),
            )
        }
        Kind::Routine => {
            let routine = data.routines.get(id).ok_or_else(missing)?;
            let calendar = data.calendar(routine);
            let days = calendar.five_weeks();
            let (done_5w, success_rate) = success(&days);
            extend(
                extend(routine, spaces(routine)),
                json!({
                    "schedule_text": routine.schedule.text(),
                    "scheduled_today": routine.schedule.scheduled(data.today), "streak": calendar.streak(),
                    "success_rate": success_rate, "done_5w": done_5w, "days": days,
                }),
            )
        }
        _ => unreachable!("only tickets have details"),
    };
    if matches!(ticket.kind, Kind::Goal | Kind::Task) {
        detail["children"] = Value::Array(data.children(id));
    }
    Ok(detail)
}

/// Every ticket, or only those of the realm with prefix `realm`.
async fn snapshot(pool: &SqlitePool, realm: Option<&str>) -> Result<Data> {
    let mut tx = pool.begin().await?;
    let realm = realm_filter(&mut tx, realm).await?;
    Data::load_in(&mut tx, realm.as_deref()).await
}

pub async fn goals(pool: &SqlitePool, realm: Option<&str>) -> Result<Value> {
    let data = snapshot(pool, realm).await?;
    let groups = ["in_progress", "formalized", "backlog", "paused", "blocked", "done", "cancelled"]
        .into_iter().filter_map(|status| {
            let goals = data.goals.values().filter(|goal| goal.status == status).map(|goal| {
                let id = goal.id.as_str();
                let mut last_activity = goal.updated_at.as_str();
                let mut routines = 0;
                let mut tasks = 0;
                for routine in data.routines.values().filter(|r| data.under(r.parent.get(), id)) {
                    routines += 1;
                    last_activity = last_activity.max(&routine.updated_at);
                    if let Some(ticks) = data.ticks.get(&routine.id) {
                        for stamp in ticks.values().filter_map(|tick| tick.ticked_at.as_deref()) {
                            last_activity = last_activity.max(stamp);
                        }
                    }
                }
                for task in data.descendant_tasks(id) {
                    tasks += 1;
                    last_activity = last_activity.max(&task.updated_at);
                    for step in data.steps(&task.id) {
                        last_activity = last_activity.max(&step.updated_at);
                    }
                }
                json!({
                    "kind": "goal", "key": goal.key, "name": goal.name, "status": status, "pinned": goal.pin.pinned,
                    "labels": goal.labels, "spaces": goal.spaces, "effective_spaces": data.ticket_spaces(goal),
                    "progress": data.progress(id), "contents": { "routines": routines, "tasks": tasks },
                    "last_activity": last_activity,
                })
            }).collect::<Vec<_>>();
            (!goals.is_empty()).then(|| json!({ "status": status, "goals": goals }))
        }).collect::<Vec<_>>();
    // Top-level tasks with child tasks: the trees that sit outside every goal.
    let no_goal = (data.tasks.values())
        .filter(|task| {
            task.parent.get().is_none()
                && (data.tasks.values()).any(|c| c.parent.parent_id.as_ref() == Some(&task.id))
        })
        .map(|task| data.task_summary(task))
        .collect::<Vec<_>>();
    Ok(json!({ "groups": groups, "no_goal": no_goal }))
}

pub async fn routines(pool: &SqlitePool, realm: Option<&str>) -> Result<Value> {
    let data = snapshot(pool, realm).await?;
    let groups = ["building", "backlog", "paused", "accomplished", "failed"]
        .into_iter().filter_map(|status| {
            let routines = data.routines.values().filter(|routine| routine.status == status)
                .map(|routine| extend(data.routine_summary(routine), json!({
                    "breadcrumb": data.breadcrumb(routine.parent.get()), "week": data.calendar(routine).week(),
                }))).collect::<Vec<_>>();
            (!routines.is_empty()).then(|| json!({ "status": status, "routines": routines }))
        }).collect::<Vec<_>>();
    Ok(json!({ "today": data.today, "groups": groups }))
}

fn picker_option(ticket: &Ticket, breadcrumb: &[Crumb<'_>]) -> Value {
    json!({ "kind": ticket.kind, "key": ticket.key, "realm": ticket.realm, "name": ticket.name, "status": ticket.status, "breadcrumb": breadcrumb })
}

pub struct ParentSearch {
    pub q: String,
    pub kinds: Option<String>,
    /// A key whose ticket and subtree are left out, so it can't become its own ancestor.
    pub exclude: Option<String>,
    pub limit: Option<usize>,
    /// A realm prefix whose tickets rank first. Other realms' tickets are still listed, so the
    /// web can show them as unavailable.
    pub realm: Option<String>,
}

#[derive(FromRow, Serialize)]
struct ParentOption {
    kind: String,
    #[serde(skip)]
    id: String,
    key: String,
    /// The realm's prefix.
    realm: String,
    name: String,
    path: String,
}

pub async fn search_parents(pool: &SqlitePool, search: ParentSearch) -> Result<Value> {
    let kinds = search.kinds.as_deref().unwrap_or("goal,task");
    let kinds = kinds.split(',').map(str::trim).collect::<Vec<_>>();
    if kinds.iter().any(|kind| !matches!(*kind, "goal" | "task")) {
        return Err(crate::db::Error::invalid(
            "kinds must be a comma-separated list of goal and task",
        ));
    }
    let exclude = match search
        .exclude
        .as_deref()
        .filter(|key| !key.trim().is_empty())
    {
        Some(key) => Some(
            crate::db::find_key(&mut *pool.acquire().await?, key)
                .await?
                .id,
        ),
        None => None,
    };
    let realm = search.realm.map(|r| r.trim().to_ascii_uppercase());
    search_ticket_options(
        pool,
        &search.q,
        &kinds,
        exclude,
        search.limit,
        realm.as_deref(),
    )
    .await
}

/// Every ticket, those of the realm `realm` (a prefix) first: links can cross realms.
pub async fn search_link_targets(
    pool: &SqlitePool,
    q: &str,
    limit: Option<usize>,
    realm: Option<&str>,
) -> Result<Value> {
    let realm = realm.map(|r| r.trim().to_ascii_uppercase());
    let kinds = ["goal", "task", "routine"];
    search_ticket_options(pool, q, &kinds, None, limit, realm.as_deref()).await
}

async fn search_ticket_options(
    pool: &SqlitePool,
    q: &str,
    kinds: &[&str],
    exclude: Option<String>,
    limit: Option<usize>,
    realm: Option<&str>,
) -> Result<Value> {
    let (key, ckey) = (key_sql("t"), key_sql("c"));
    let path = "CASE WHEN a.path = '' THEN a.name ELSE a.path || ' › ' || a.name END";
    let prefix = |t: &str| format!("(SELECT prefix FROM realms WHERE id = {t}.realm_id)");
    let (realm_t, realm_c) = (prefix("t"), prefix("c"));
    let parents = sqlx::query_as::<_, ParentOption>(&format!(
        "WITH RECURSIVE parents(kind, id, key, realm, name, path) AS (
            SELECT t.type, t.id, {key}, {realm_t}, t.name, '' FROM tickets t
            WHERE t.parent_id IS NULL AND t.id IS NOT ?1
            UNION ALL
            SELECT c.type, c.id, {ckey}, {realm_c}, c.name, {path}
            FROM parents a JOIN tickets c ON c.parent_id = a.id
            -- Routines are never parents.
            WHERE a.kind != 'routine' AND c.id IS NOT ?1
        )
        SELECT * FROM parents"
    ))
    .bind(exclude)
    .fetch_all(pool)
    .await?;

    let q = q.to_lowercase();
    let wanted = parse_key(q.trim()).map(|(prefix, number)| format!("{prefix}-{number}"));
    let mut matches = parents
        .into_iter()
        .filter(|parent| kinds.contains(&parent.kind.as_str()))
        .filter_map(|parent| {
            let exact = wanted.as_ref().is_some_and(|key| *key == parent.key);
            let name = parent.name.to_lowercase();
            let prefix = name.starts_with(&q);
            (exact || prefix || name.contains(&q) || parent.path.to_lowercase().contains(&q)).then(
                || {
                    let kind = ["goal", "task", "routine"]
                        .iter()
                        .position(|k| *k == parent.kind);
                    let elsewhere = realm.is_some_and(|realm| realm != parent.realm);
                    let rank = (!exact, elsewhere, !prefix, kind, name, parent.id.clone());
                    (rank, parent)
                },
            )
        })
        .collect::<Vec<_>>();
    matches.sort_unstable_by(|(a, _), (b, _)| a.cmp(b));
    let items = matches
        .into_iter()
        .take(limit.unwrap_or(20))
        .map(|(_, parent)| parent)
        .collect::<Vec<_>>();
    Ok(json!({ "items": items }))
}

fn like_escape(q: &str) -> String {
    q.replace('!', "!!").replace('%', "!%").replace('_', "!_")
}

/// Labels in use whose name contains `q` (case-insensitive): prefix matches first, then by usage.
pub async fn search_labels(pool: &SqlitePool, q: &str, limit: Option<i64>) -> Result<Value> {
    search_tags(pool, "labels", q, limit, None).await
}

/// Spaces in use, ranked like labels. `count` is the tickets that set the space themselves, in
/// the realm `realm` (a prefix) when given.
pub async fn search_spaces(
    pool: &SqlitePool,
    q: &str,
    limit: Option<i64>,
    realm: Option<&str>,
) -> Result<Value> {
    let realm = realm_filter(&mut *pool.acquire().await?, realm).await?;
    search_tags(pool, "spaces", q, limit, realm).await
}

async fn search_tags(
    pool: &SqlitePool,
    table: &str,
    q: &str,
    limit: Option<i64>,
    realm: Option<String>,
) -> Result<Value> {
    let escaped = like_escape(q.trim());
    let tag_id = if table == "spaces" {
        "space_id"
    } else {
        "label_id"
    };
    let labels = sqlx::query_as::<_, (String, i64)>(&format!(
        "SELECT {table}.name, count(*) AS uses FROM {table}
         JOIN ticket_{table} ON ticket_{table}.{tag_id} = {table}.id
         JOIN tickets ON tickets.id = ticket_{table}.ticket_id
         WHERE {table}.name LIKE ?1 ESCAPE '!' AND (?4 IS NULL OR tickets.realm_id = ?4)
         GROUP BY {table}.id
         ORDER BY {table}.name LIKE ?2 ESCAPE '!' DESC, uses DESC, {table}.name
         LIMIT ?3"
    ))
    .bind(format!("%{escaped}%"))
    .bind(format!("{escaped}%"))
    .bind(limit.unwrap_or(20))
    .bind(realm)
    .fetch_all(pool)
    .await?;
    Ok(json!(
        labels
            .into_iter()
            .map(|(name, count)| json!({ "name": name, "count": count }))
            .collect::<Vec<_>>()
    ))
}

/// Every space in use with `count` (tickets that set it themselves) and `inherited_count`
/// (tickets that only inherit it), most used first.
pub async fn spaces(pool: &SqlitePool, realm: Option<&str>) -> Result<Value> {
    let data = snapshot(pool, realm).await?;
    let mut counts = std::collections::BTreeMap::<String, (usize, usize)>::new();
    for ticket in data.tickets() {
        for name in data.ticket_spaces(ticket) {
            let (count, inherited) = counts.entry(name.clone()).or_default();
            if ticket.spaces.contains(&name) {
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

/// Open tasks whose name contains `q` (case-insensitive), or whose key is `q`, which comes first;
/// then most recently updated first.
pub async fn search_tasks(
    pool: &SqlitePool,
    q: &str,
    space: Option<&str>,
    realm: Option<&str>,
) -> Result<Value> {
    let data = snapshot(pool, realm).await?;
    let key = parse_key(q.trim()).map(|(prefix, number)| format!("{prefix}-{number}"));
    let q = q.to_lowercase();
    let mut tasks = (data.tasks.values())
        .filter(|task| open(&task.status))
        .filter(|task| key.as_ref() == Some(&task.key) || task.name.to_lowercase().contains(&q))
        .collect::<Vec<_>>();
    tasks.sort_by_key(|task| {
        let exact = key.as_ref() == Some(&task.key);
        std::cmp::Reverse((exact, &task.updated_at, &task.id))
    });
    Ok(json!(
        (tasks.into_iter())
            .filter(|task| data.in_space(task, space))
            .take(20)
            .map(|task| picker_option(task, &data.breadcrumb(task.parent.get())))
            .collect::<Vec<_>>()
    ))
}

/// A task row on Items or the Backlog.
fn row(data: &Data, ticket: &Ticket) -> Value {
    json!({
        "kind": ticket.kind, "key": ticket.key, "name": ticket.name, "status": ticket.status,
        "pinned": ticket.pin.pinned, "breadcrumb": data.breadcrumb(ticket.parent.get()), "labels": ticket.labels,
        "spaces": ticket.spaces, "effective_spaces": data.ticket_spaces(ticket),
    })
}

/// Tasks in every status, newest update first.
pub async fn all_items(pool: &SqlitePool, realm: Option<&str>) -> Result<Value> {
    let data = snapshot(pool, realm).await?;
    let mut items = data.tasks.values().collect::<Vec<_>>();
    items
        .sort_unstable_by_key(|ticket| (std::cmp::Reverse(ticket.updated_at.as_str()), &ticket.id));
    Ok(json!(
        items
            .into_iter()
            .map(|ticket| row(&data, ticket))
            .collect::<Vec<_>>()
    ))
}

/// Backlog rows, only those whose effective spaces include `space` when given. A task whose
/// parent task is in backlog too is left out: the parent's row stands for it.
pub async fn backlog(pool: &SqlitePool, space: Option<&str>, realm: Option<&str>) -> Result<Value> {
    let mut tx = pool.begin().await?;
    let realm = realm_filter(&mut tx, realm).await?;
    let data = Data::load_in(&mut tx, realm.as_deref()).await?;
    let mut sections = HashMap::<_, Vec<Value>>::new();
    for member in backlog_members(&mut tx)
        .await?
        .into_iter()
        .filter(|m| !m.nested)
    {
        let Some(ticket) = data.get(member.kind, &member.id) else {
            continue;
        };
        if data.in_space(ticket, space) {
            sections
                .entry(member.list_id)
                .or_default()
                .push(row(&data, ticket));
        }
    }
    let lists = sqlx::query_as::<_, BacklogList>(&format!(
        "{BACKLOG_LIST_SELECT} WHERE ?1 IS NULL OR l.realm_id = ?1
         ORDER BY (SELECT position FROM realms WHERE id = l.realm_id), l.position, l.id"
    ))
    .bind(realm)
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .map(|list| {
        let items = sections.remove(&Some(list.id.clone())).unwrap_or_default();
        extend(list, json!({ "items": items }))
    })
    .collect::<Vec<_>>();
    Ok(json!({ "general": sections.remove(&None).unwrap_or_default(), "lists": lists }))
}

pub async fn sidebar(pool: &SqlitePool, realm: Option<&str>) -> Result<Value> {
    let mut tx = pool.begin().await?;
    let realm = realm_filter(&mut tx, realm).await?;
    let data = Data::load_in(&mut tx, realm.as_deref()).await?;
    let mut environment_counts = HashMap::<_, usize>::new();
    let mut focus = 0;
    for (_, step) in data.focus_steps(None).filter(|(_, step)| step_open(step)) {
        if step.pin.pinned || step.due.is_some_and(|date| date <= data.today) {
            focus += 1;
            for id in &step.environment_ids {
                *environment_counts.entry(id.as_str()).or_default() += 1;
            }
        }
    }
    focus += data
        .focus_routines()
        .into_iter()
        .filter(|r| data.calendar(r).day(data.today).value == "pending")
        .count();
    let summary = |p: &Ticket| json!({ "kind": p.kind, "key": p.key, "name": p.name, "progress": data.progress(&p.id) });
    // A pinned task is on the Board, so the sidebar lists pinned goals only.
    let pinned = (data.goals.values())
        .filter(|goal| goal.pin.pinned)
        .map(summary)
        .collect::<Vec<_>>();
    let environments = environments_in(&mut tx)
        .await?
        .into_iter()
        .map(|env| {
            let count = environment_counts
                .get(env.id.as_str())
                .copied()
                .unwrap_or_default();
            extend(env, json!({ "count": count }))
        })
        .collect::<Vec<_>>();
    Ok(json!({
        "today": data.today,
        "counts": {
            "focus": focus, "board": data.tasks.values().filter(|t| t.pin.pinned && open(&t.status)).count(),
            "goals": data.goals.values().filter(|g| open(&g.status)).count(),
            "routines": data.routines.values().filter(|r| r.status == "building").count(),
            "backlog": backlog_members(&mut tx).await?.iter().filter(|m| !m.nested && data.tasks.contains_key(&m.id)).count(),
        },
        "pinned": pinned, "environments": environments,
    }))
}

pub async fn focus(
    pool: &SqlitePool,
    env: Option<&str>,
    show_done: bool,
    compact: bool,
    realm: Option<&str>,
) -> Result<Value> {
    let data = snapshot(pool, realm).await?;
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
    // Grouped by parent. A routine whose parent was deleted outside the server has none.
    let mut routine_groups = Vec::<(Option<TicketRef>, Vec<Value>)>::new();
    for routine in scheduled
        .iter()
        .filter(|r| r.schedule.scheduled(data.today))
    {
        routine_count += 1;
        let parent = routine.parent.get();
        let summary = if compact {
            json!({
                "kind": "routine", "key": routine.key, "name": routine.name, "status": routine.status,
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
            let parent = parent.as_ref().and_then(|p| data.ticket(p));
            let breadcrumb = parent.map_or_else(Vec::new, |p| data.breadcrumb(p.parent.get()));
            let parent = parent.map(|p| extend(Crumb::of(p), json!({ "status": p.status })));
            if compact {
                json!({ "parent": parent, "routines": routines })
            } else {
                json!({ "parent": parent, "breadcrumb": breadcrumb, "routines": routines })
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
    coming_up.sort_by_key(|(_, step)| (step.due, &step.id));
    let coming_up = coming_up
        .iter()
        .map(|(task, step)| {
            extend(
                step,
                json!({ "task": { "kind": "task", "key": task.key, "name": task.name } }),
            )
        })
        .collect::<Vec<_>>();

    let rail_routines = scheduled
        .iter()
        .map(|r| {
            json!({
                "kind": "routine", "key": r.key, "name": r.name, "scheduled_today": r.schedule.scheduled(data.today), "week": data.calendar(r).week(),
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
    rows: Vec<(&Ticket, &Step)>,
    sort_key: impl Fn(&Step) -> K,
    compact: bool,
) -> Vec<Value> {
    let mut groups = Vec::<(&Ticket, Vec<&Step>)>::new();
    for (task, step) in rows {
        if let Some((_, steps)) = groups.last_mut().filter(|(t, _)| t.id == task.id) {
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
                    "kind": "task", "key": task.key, "name": task.name, "status": task.status,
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

/// The Board. `goals` holds goal keys: a task shows when any ancestor goal has one of them.
pub async fn board(
    pool: &SqlitePool,
    pinned: bool,
    goals: &BTreeSet<String>,
    space: Option<&str>,
    realm: Option<&str>,
) -> Result<Value> {
    let data = snapshot(pool, realm).await?;
    let mut tasks = data
        .tasks
        .values()
        .filter(|task| {
            (!pinned || task.pin.pinned)
                && (goals.is_empty()
                    || data
                        .breadcrumb(task.parent.get())
                        .iter()
                        .filter(|crumb| crumb.kind == Kind::Goal)
                        .filter_map(|crumb| data.goals.get(crumb.id))
                        .any(|goal| goals.contains(&goal.key)))
                && data.in_space(task, space)
                && (task.pin.pinned
                    || open(&task.status)
                    || local_date(&task.updated_at) >= data.today - Days::new(6))
        })
        .collect::<Vec<_>>();
    tasks.sort_by_key(|task| (&task.pin.pinned_at, &task.id));
    let columns = [
        ("todo", &["backlog", "todo"][..]), ("in_progress", &["in_progress"][..]),
        ("paused_blocked", &["paused", "blocked"][..]), ("done_cancelled", &["done", "cancelled"][..]),
    ].into_iter().map(|(id, statuses)| {
        let items = (tasks.iter().copied())
            .filter(|task| statuses.contains(&task.status.as_str()))
            .map(|task| json!({ "kind": "task", "task": data.task_summary(task), "breadcrumb": data.breadcrumb(task.parent.get()) }))
            .collect::<Vec<_>>();
        json!({ "id": id, "task_count": items.len(), "items": items })
    }).collect::<Vec<_>>();
    Ok(json!({ "today": data.today, "columns": columns }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn parent_and_link_target_searches_share_ticket_tree() {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
        crate::db::migrate(&pool).await.unwrap();
        sqlx::query(
            "INSERT INTO tickets (id, type, number, name, status, parent_id, realm_id)
             SELECT column1, column2, column3, column4, column5, column6, (SELECT id FROM realms) FROM (VALUES
                ('goal', 'goal', 1, 'Garden', 'backlog', NULL),
                ('parent', 'task', 2, 'Plant herbs', 'done', 'goal'),
                ('task', 'task', 3, 'Seed order for LIFE-4', 'cancelled', 'parent'),
                ('routine', 'routine', 4, 'Water herbs', 'backlog', 'parent'),
                ('root-routine', 'routine', 5, 'Check forecast', 'backlog', NULL))",
        )
        .execute(&pool)
        .await
        .unwrap();

        let keys = |results: Value| {
            results["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["key"].clone())
                .collect::<Vec<_>>()
        };

        let targets = search_link_targets(&pool, "", None, None).await.unwrap();
        assert_eq!(
            keys(targets),
            ["LIFE-1", "LIFE-2", "LIFE-3", "LIFE-5", "LIFE-4"]
        );

        let ranked = search_link_targets(&pool, "LIFE-4", None, None)
            .await
            .unwrap();
        assert_eq!(keys(ranked), ["LIFE-4", "LIFE-3"]);

        let parents = |exclude| ParentSearch {
            q: String::new(),
            kinds: Some("goal,task".into()),
            exclude,
            limit: None,
            realm: None,
        };
        let candidates = search_parents(&pool, parents(None)).await.unwrap();
        assert_eq!(keys(candidates), ["LIFE-1", "LIFE-2", "LIFE-3"]);

        // A task's own subtree is left out, so it can't become its own ancestor.
        let remaining = search_parents(&pool, parents(Some("LIFE-2".into())))
            .await
            .unwrap();
        assert_eq!(keys(remaining), ["LIFE-1"]);
        let remaining = search_parents(&pool, parents(Some("life-3".into())))
            .await
            .unwrap();
        assert_eq!(keys(remaining), ["LIFE-1", "LIFE-2"]);
        let error = search_parents(
            &pool,
            ParentSearch {
                kinds: Some("project".into()),
                ..parents(None)
            },
        )
        .await
        .unwrap_err();
        assert_eq!(
            error.1,
            "kinds must be a comma-separated list of goal and task"
        );
    }

    async fn pool() -> SqlitePool {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
        crate::db::migrate(&pool).await.unwrap();
        pool
    }

    /// Creates a ticket and returns its key.
    async fn create(pool: &SqlitePool, kind: Kind, data: Value) -> String {
        let ticket = crate::writes::create(pool, kind, crate::writes::in_life(data))
            .await
            .unwrap();
        ticket["key"].as_str().unwrap().to_owned()
    }

    async fn reference(pool: &SqlitePool, key: &str) -> TicketRef {
        crate::db::find_key(&mut pool.acquire().await.unwrap(), key)
            .await
            .unwrap()
    }

    async fn steps(pool: &SqlitePool, key: &str, statuses: &[&str]) {
        let task = reference(pool, key).await;
        for status in statuses {
            let step = json!({ "text": "Step", "status": status });
            crate::writes::add_step(pool, &task, step).await.unwrap();
        }
    }

    #[tokio::test]
    async fn progress_rolls_up_steps_and_child_tasks() {
        let pool = pool().await;
        let progress = async |key: &str| {
            let detail = detail(&pool, &reference(&pool, key).await).await.unwrap();
            let p = &detail["progress"];
            (p["done"].as_u64().unwrap(), p["total"].as_u64().unwrap())
        };
        let task = |name: &str, parent: Option<&str>, status: &str| json!({ "name": name, "parent": parent, "status": status });
        // 3 steps, one done and one skipped: 2/3.
        let own = create(&pool, Kind::Task, task("Own", None, "todo")).await;
        steps(&pool, &own, &["done", "skip", "todo"]).await;
        assert_eq!(progress(&own).await, (2, 3));
        // An empty task has no bar.
        let empty = create(&pool, Kind::Task, task("Empty", None, "todo")).await;
        assert_eq!(progress(&empty).await, (0, 0));
        // No steps and two empty children, one done: 1/2.
        let two = create(&pool, Kind::Task, task("Two", None, "todo")).await;
        create(&pool, Kind::Task, task("a", Some(&two), "done")).await;
        create(&pool, Kind::Task, task("b", Some(&two), "todo")).await;
        assert_eq!(progress(&two).await, (1, 2));
        // A done child with open steps counts as complete; a cancelled one counts nothing;
        // routines never count.
        let mixed = create(&pool, Kind::Task, task("Mixed", None, "todo")).await;
        let done = create(&pool, Kind::Task, task("done", Some(&mixed), "done")).await;
        steps(&pool, &done, &["done", "done", "done", "todo", "todo"]).await;
        let cancelled = create(&pool, Kind::Task, task("x", Some(&mixed), "cancelled")).await;
        steps(&pool, &cancelled, &["done", "done", "done", "done"]).await;
        create(
            &pool,
            Kind::Routine,
            json!({ "name": "r", "parent": mixed }),
        )
        .await;
        assert_eq!(progress(&mixed).await, (5, 5));
        // Own steps plus a child's: 2 own (1 done) and 4 in the child (2 done): 3/6.
        let both = create(&pool, Kind::Task, task("Both", None, "todo")).await;
        steps(&pool, &both, &["done", "todo"]).await;
        let child = create(&pool, Kind::Task, task("c", Some(&both), "in_progress")).await;
        steps(&pool, &child, &["done", "done", "todo", "todo"]).await;
        assert_eq!(progress(&both).await, (3, 6));
        // Three levels: A > B > C, C with 2 steps (1 done), B with 1 step (done).
        let a = create(&pool, Kind::Task, task("A", None, "todo")).await;
        let b = create(&pool, Kind::Task, task("B", Some(&a), "todo")).await;
        let c = create(&pool, Kind::Task, task("C", Some(&b), "todo")).await;
        steps(&pool, &c, &["done", "todo"]).await;
        steps(&pool, &b, &["done"]).await;
        assert_eq!((progress(&b).await, progress(&a).await), ((2, 3), (2, 3)));
        // A goal: one task with 10 steps (5 done) and one empty task: 5/11. Subgoals add theirs.
        let goal = create(&pool, Kind::Goal, json!({ "name": "G" })).await;
        let ten = create(&pool, Kind::Task, task("Ten", Some(&goal), "in_progress")).await;
        steps(&pool, &ten, &["done"; 5]).await;
        steps(&pool, &ten, &["todo"; 5]).await;
        create(&pool, Kind::Task, task("Nothing", Some(&goal), "todo")).await;
        assert_eq!(progress(&goal).await, (5, 11));
        let top = create(&pool, Kind::Goal, json!({ "name": "Top" })).await;
        crate::writes::update(
            &pool,
            Kind::Goal,
            &reference(&pool, &goal).await.id,
            json!({ "parent": top }),
        )
        .await
        .unwrap();
        assert_eq!(progress(&top).await, (5, 11));

        // Pages show the same numbers, and pinned steps count through the subtree.
        let first = reference(&pool, &c).await;
        let pinned =
            crate::writes::add_step(&pool, &first, json!({ "text": "Pin", "pinned": true }))
                .await
                .unwrap();
        assert_eq!(pinned["pinned"], true);
        let item = detail(&pool, &reference(&pool, &a).await).await.unwrap();
        assert_eq!(item["pinned_step_count"], 1);
        assert_eq!(
            item["children"][0]["children"][0]["progress"],
            json!({ "done": 1, "total": 3 })
        );
        assert_eq!(item["progress"], json!({ "done": 2, "total": 4 }));
        let goals = goals(&pool, None).await.unwrap();
        let rows = goals["groups"][0]["goals"].as_array().unwrap();
        let row = rows.iter().find(|row| row["key"] == top).unwrap();
        assert_eq!(row["progress"], json!({ "done": 5, "total": 11 }));
        assert_eq!(row["contents"], json!({ "tasks": 2, "routines": 0 }));
    }

    #[tokio::test]
    async fn detail_rolls_up_a_deep_task_chain() {
        let pool = pool().await;
        let root = create(&pool, Kind::Goal, json!({ "name": "Root" })).await;
        let mut leaf = root.clone();
        for _ in 0..200 {
            leaf = create(
                &pool,
                Kind::Task,
                json!({ "name": "Nested", "parent": leaf }),
            )
            .await;
        }
        let step = crate::writes::add_step(
            &pool,
            &reference(&pool, &leaf).await,
            json!({ "text": "Leaf step", "pinned": true }),
        )
        .await
        .unwrap();
        assert_eq!(step["pinned"], true);

        let page = detail(&pool, &reference(&pool, &root).await).await.unwrap();
        assert_eq!(page["progress"], json!({ "done": 0, "total": 1 }));
        let mut node = &page;
        for _ in 0..200 {
            node = &node["children"][0];
            assert_eq!(node["progress"], json!({ "done": 0, "total": 1 }));
            assert_eq!(node["pinned_step_count"], 1);
        }
        assert_eq!(node["key"], leaf);
        assert_eq!(node["children"], json!([]));
        assert!(serde_json::to_string(&page).unwrap().contains(&leaf));
    }

    #[tokio::test]
    async fn reorder_children_keeps_omitted_kinds_in_their_slots() {
        let pool = pool().await;
        let goal = create(&pool, Kind::Goal, json!({ "name": "Root" })).await;
        let task = create(&pool, Kind::Task, json!({ "name": "Task", "parent": goal })).await;
        let child = create(
            &pool,
            Kind::Goal,
            json!({ "name": "Child goal", "parent": goal }),
        )
        .await;
        let routine = create(
            &pool,
            Kind::Routine,
            json!({ "name": "Routine", "parent": goal }),
        )
        .await;
        let parent = reference(&pool, &goal).await;
        crate::writes::reorder_children(&pool, &parent, &json!({ "keys": [routine, task] }))
            .await
            .unwrap();
        let numbers: Vec<i64> =
            sqlx::query_scalar("SELECT number FROM tickets WHERE parent_id = ? ORDER BY position")
                .bind(&parent.id)
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(numbers, [4, 3, 2]);
        let detail_order = || async {
            let page = detail(&pool, &parent).await.unwrap();
            page["children"]
                .as_array()
                .unwrap()
                .iter()
                .map(|node| node["key"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            detail_order().await,
            [routine.as_str(), child.as_str(), task.as_str()]
        );
        crate::writes::reorder_children(&pool, &parent, &json!({ "keys": [child, task, routine] }))
            .await
            .unwrap();
        assert_eq!(detail_order().await, [child, task, routine]);
    }

    #[tokio::test]
    async fn backlog_hides_children_of_backlog_tasks_and_keeps_their_place() {
        let pool = pool().await;
        let parent = create(&pool, Kind::Task, json!({ "name": "Parent" })).await; // LIFE-1
        create(
            &pool,
            Kind::Task,
            json!({ "name": "Child", "parent": parent }),
        )
        .await; // LIFE-2
        create(&pool, Kind::Task, json!({ "name": "Other" })).await; // LIFE-3
        let rows = async || {
            let backlog = backlog(&pool, None, None).await.unwrap();
            (backlog["general"].as_array().unwrap().iter())
                .map(|row| row["key"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(rows().await, ["LIFE-1", "LIFE-3"]);
        assert_eq!(sidebar(&pool, None).await.unwrap()["counts"]["backlog"], 2);
        // The index counts shown rows. Moving LIFE-1 leaves LIFE-2 in the middle slot.
        crate::writes::move_backlog(
            &pool,
            json!({ "key": "LIFE-1", "index": 1, "list_id": null }),
        )
        .await
        .unwrap();
        assert_eq!(rows().await, ["LIFE-3", "LIFE-1"]);
        crate::writes::move_backlog(
            &pool,
            json!({ "key": "LIFE-1", "index": 0, "list_id": null }),
        )
        .await
        .unwrap();
        assert_eq!(rows().await, ["LIFE-1", "LIFE-3"]);
        crate::writes::update(
            &pool,
            Kind::Task,
            &reference(&pool, "LIFE-2").await.id,
            json!({ "parent": null }),
        )
        .await
        .unwrap();
        assert_eq!(rows().await, ["LIFE-1", "LIFE-2", "LIFE-3"]);
    }

    #[tokio::test]
    async fn board_and_sidebar_show_pinned_tasks_and_goals() {
        let pool = pool().await;
        let goal = create(&pool, Kind::Goal, json!({ "name": "G", "pinned": true })).await; // LIFE-1
        create(&pool, Kind::Goal, json!({ "name": "Other" })).await; // LIFE-2
        let parent = create(
            &pool,
            Kind::Task,
            json!({ "name": "P", "parent": goal, "pinned": true }),
        )
        .await; // LIFE-3
        create(
            &pool,
            Kind::Task,
            json!({ "name": "C", "parent": parent, "pinned": true }),
        )
        .await; // LIFE-4
        let board = board(&pool, true, &BTreeSet::new(), None, None)
            .await
            .unwrap();
        let todo = &board["columns"][0];
        assert_eq!(todo["task_count"], 2);
        assert_eq!(
            todo["items"][1],
            json!({
                "kind": "task", "task": todo["items"][1]["task"],
                "breadcrumb": [{ "kind": "goal", "key": "LIFE-1", "name": "G" }, { "kind": "task", "key": "LIFE-3", "name": "P" }],
            })
        );
        assert_eq!(
            todo["items"][0]["task"]["progress"],
            json!({ "done": 0, "total": 1 })
        );
        let sidebar = sidebar(&pool, None).await.unwrap();
        assert_eq!(
            sidebar["pinned"],
            json!([{ "kind": "goal", "key": "LIFE-1", "name": "G", "progress": { "done": 0, "total": 1 } }])
        );
        assert!(sidebar.get("pinned_projects").is_none());
        assert_eq!(sidebar["counts"]["board"], 2);
    }

    #[tokio::test]
    async fn list_reads_filter_by_realm() {
        let pool = pool().await;
        crate::realms::create(&pool, json!({ "prefix": "HMLB", "name": "HomeLab" }))
            .await
            .unwrap();
        let today = crate::logic::today();
        for realm in ["LIFE", "HMLB"] {
            let goal = create(&pool, Kind::Goal, json!({ "name": "Goal", "realm": realm, "pinned": true, "spaces": [realm.to_lowercase()] })).await;
            let task = create(
                &pool,
                Kind::Task,
                json!({ "name": format!("{realm} task"), "parent": goal, "pinned": true }),
            )
            .await;
            let step = json!({ "text": "Due", "due": today });
            crate::writes::add_step(&pool, &reference(&pool, &task).await, step)
                .await
                .unwrap();
            create(
                &pool,
                Kind::Routine,
                json!({ "name": "R", "parent": goal, "pinned": true }),
            )
            .await;
            create(
                &pool,
                Kind::Task,
                json!({ "name": format!("{realm} later"), "realm": realm }),
            )
            .await;
            crate::writes::create(
                &pool,
                Kind::BacklogList,
                json!({ "name": realm, "realm": realm }),
            )
            .await
            .unwrap();
        }
        // The same numbers in both realms: LIFE-1..4 and HMLB-1..4.
        let keys = |rows: &Value| {
            (rows.as_array().unwrap().iter())
                .map(|row| {
                    row["key"]
                        .as_str()
                        .or(row["task"]["key"].as_str())
                        .unwrap()
                        .to_owned()
                })
                .collect::<Vec<_>>()
        };
        let sidebar_in = async |realm| sidebar(&pool, realm).await.unwrap();
        let life = sidebar_in(Some("life")).await;
        assert_eq!(
            life["counts"],
            json!({ "focus": 2, "board": 1, "goals": 1, "routines": 1, "backlog": 1 })
        );
        assert_eq!(keys(&life["pinned"]), ["LIFE-1"]);
        assert_eq!(sidebar_in(None).await["counts"]["focus"], 4);
        assert_eq!(sidebar_in(None).await["counts"]["board"], 2);

        let page = goals(&pool, Some("HMLB")).await.unwrap();
        assert_eq!(keys(&page["groups"][0]["goals"]), ["HMLB-1"]);
        let routines = routines(&pool, Some("HMLB")).await.unwrap();
        assert_eq!(keys(&routines["groups"][0]["routines"]), ["HMLB-3"]);
        let board_of = async |goals: &[&str], realm| {
            let goals = goals.iter().map(|g| g.to_string()).collect();
            let board = board(&pool, true, &goals, None, realm).await.unwrap();
            keys(&board["columns"][0]["items"])
        };
        assert_eq!(board_of(&[], Some("HMLB")).await, ["HMLB-2"]);
        assert_eq!(board_of(&[], None).await.len(), 2);
        // Goal filters match whole keys: LIFE-1 and HMLB-1 share a number.
        assert_eq!(board_of(&["HMLB-1"], None).await, ["HMLB-2"]);
        assert_eq!(board_of(&["LIFE-1"], None).await, ["LIFE-2"]);

        let page = backlog(&pool, None, Some("LIFE")).await.unwrap();
        assert_eq!(keys(&page["general"]), ["LIFE-4"]);
        assert_eq!(page["lists"].as_array().unwrap().len(), 1);
        let page = backlog(&pool, None, None).await.unwrap();
        assert_eq!(keys(&page["general"]), ["LIFE-4", "HMLB-4"]);
        let lists = (page["lists"].as_array().unwrap().iter())
            .map(|l| l["realm"].clone())
            .collect::<Vec<_>>();
        assert_eq!(lists, ["LIFE", "HMLB"]);
        // A move counts the rows the filtered page shows.
        crate::writes::move_backlog(
            &pool,
            json!({ "key": "HMLB-4", "index": 0, "list_id": null, "realm": "HMLB" }),
        )
        .await
        .unwrap();
        assert_eq!(
            keys(&backlog(&pool, None, Some("HMLB")).await.unwrap()["general"]),
            ["HMLB-4"]
        );
        crate::writes::move_backlog(
            &pool,
            json!({ "key": "HMLB-4", "index": 0, "list_id": null }),
        )
        .await
        .unwrap();
        assert_eq!(
            keys(&backlog(&pool, None, None).await.unwrap()["general"]),
            ["HMLB-4", "LIFE-4"]
        );

        assert_eq!(
            keys(&all_items(&pool, Some("HMLB")).await.unwrap()).len(),
            2
        );
        let tasks = search_tasks(&pool, "", None, Some("HMLB")).await.unwrap();
        assert!(keys(&tasks).iter().all(|key| key.starts_with("HMLB-")));
        assert_eq!(tasks[0]["realm"], "HMLB");
        let tasks = search_tasks(&pool, "hmlb-2", None, None).await.unwrap();
        assert_eq!(keys(&tasks)[0], "HMLB-2");
        let focus_in = async |realm| focus(&pool, None, false, false, realm).await.unwrap();
        assert_eq!(keys(&focus_in(Some("LIFE")).await["due"]), ["LIFE-2"]);
        assert_eq!(focus_in(None).await["due"].as_array().unwrap().len(), 2);
        assert_eq!(
            focus_in(Some("HMLB")).await["routines"][0]["routines"][0]["key"],
            "HMLB-3"
        );
        let names = |value: Value| {
            (value.as_array().unwrap().iter())
                .map(|s| s["name"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(spaces(&pool, Some("HMLB")).await.unwrap()), ["hmlb"]);
        assert_eq!(
            names(search_spaces(&pool, "", None, Some("LIFE")).await.unwrap()),
            ["life"]
        );
        assert_eq!(
            names(search_spaces(&pool, "", None, None).await.unwrap()).len(),
            2
        );

        // Pickers list every realm, the preferred one first, and say which realm each is in.
        let targets = search_link_targets(&pool, "goal", None, Some("hmlb"))
            .await
            .unwrap();
        let found = keys(&targets["items"]);
        let realms = found
            .iter()
            .map(|key| key.split('-').next().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(realms, ["HMLB", "HMLB", "HMLB", "LIFE", "LIFE", "LIFE"]);
        let parents = |realm: &str| ParentSearch {
            q: "task".into(),
            kinds: None,
            exclude: None,
            limit: None,
            realm: Some(realm.into()),
        };
        let found = search_parents(&pool, parents("LIFE")).await.unwrap();
        assert_eq!(found["items"][0]["realm"], "LIFE");
        assert_eq!(
            found["items"].as_array().unwrap().last().unwrap()["realm"],
            "HMLB"
        );

        let error = goals(&pool, Some("NOPE")).await.unwrap_err();
        assert_eq!(
            (error.0.as_u16(), error.1.as_str()),
            (404, "realm NOPE not found")
        );
    }
}
