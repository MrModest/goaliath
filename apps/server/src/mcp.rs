use std::{borrow::Cow, sync::Arc};

use chrono::NaiveDate;
use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
        ListToolsResult, PaginatedRequestParams, ProtocolVersion, ServerCapabilities, ServerConfig,
        Tool, ToolAnnotations,
    },
    service::RequestContext,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::never::NeverSessionManager,
    },
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sqlx::SqlitePool;

use crate::{
    db::{self, Error, Kind, Result, TICKETS, TicketRef},
    links, pages,
    search::{self, Index},
    writes::{self, PARENTS, argument, entity_schema, object_schema},
};

const INSTRUCTIONS: &str = "Goals, tasks and routines are tickets. The hierarchy is Goal > Task > Step, and tasks nest: a task can have child tasks at any depth as well as its own steps, and can stand without a goal. Goals can sit under goals. Routines belong to a goal or a task. Use create_child, attach_child and detach_parent to build and change the tree. Pinning a step puts it in Focus. Pinning a task puts it on the Board and moves it from backlog to todo. New tasks start in backlog status, and the Backlog lists only those still in it, leaving out a task whose parent task is also in backlog. Every ticket has a key such as G-1, T-2 or R-3, which people read in the app, and every tool names tickets by key: key, task_key, parent_key, parent, root, keys and link ends. Steps, comments, links, environments and backlog lists are named by their id, a UUID. Put a key in a search query to get that ticket first. Use search or get_outline first to find where things belong before creating. Tickets can carry spaces (scopes such as homelab or household) that their descendants inherit; pass space to search, get_outline, search_tasks or get_backlog to stay within one, and list_spaces shows those in use.";
const UPDATES: &[(&str, Kind, &str)] = &[
    (
        "update_goal",
        Kind::Goal,
        "Patch a goal's name, description, status, sidebar pin, labels or spaces.",
    ),
    (
        "update_task",
        Kind::Task,
        "Patch a task, including its Board pin (pinning a backlog task makes it todo), backlog list, parent (a key) or deadline (YYYY-MM-DD). Null clears optional fields or moves the task to the general backlog for backlog_list_id.",
    ),
    (
        "update_routine",
        Kind::Routine,
        "Patch a routine's schedule, status, pin, parent (a key), labels or spaces. Use YYYY-MM-DD for anchor_date and null to clear time.",
    ),
    (
        "update_step",
        Kind::Step,
        "Patch a step by id, move it with task_key or pin it to Focus. Use YYYY-MM-DD for due, null to clear it and environment_ids to replace the whole set.",
    ),
];

pub struct Mcp(SqlitePool, Arc<Index>);

pub fn service(
    pool: SqlitePool,
    index: Arc<Index>,
) -> StreamableHttpService<Mcp, NeverSessionManager> {
    StreamableHttpService::new(
        move || Ok(Mcp(pool.clone(), index.clone())),
        Arc::new(NeverSessionManager::default()),
        StreamableHttpServerConfig::default()
            .disable_allowed_hosts()
            .with_legacy_session_mode(false)
            .with_stateless_protocol_metadata_required(true)
            .with_json_response(true),
    )
}

fn tool(name: &'static str, description: &str, schema: Value) -> Tool {
    let (read_only, destructive, idempotent) = match name {
        "get_version" | "get_focus" | "get_backlog" | "list_goals" | "list_routines"
        | "list_environments" | "get_item" | "search_tasks" | "list_comments" | "search"
        | "get_outline" | "get_hierarchy" | "list_spaces" => (true, false, true),
        "create_goal" | "create_task" | "create_child" | "create_routine" | "add_step"
        | "add_steps" | "add_comment" => (false, false, false),
        "add_link" => (false, false, true),
        "update_goal" | "update_task" | "update_routine" | "update_step" | "edit_comment"
        | "tick_routine" | "reorder_children" | "attach_child" | "detach_parent" => {
            (false, false, true)
        }
        "delete_item" | "delete_step" | "delete_comment" | "delete_link" => (false, true, true),
        _ => panic!("missing annotations for {name}"),
    };
    let title = name
        .split('_')
        .map(|word| {
            let mut chars = word.chars();
            chars.next().unwrap().to_uppercase().collect::<String>() + chars.as_str()
        })
        .collect::<Vec<_>>()
        .join(" ");
    Tool::new(
        name,
        description.to_owned(),
        schema.as_object().unwrap().clone(),
    )
    .with_annotations(
        ToolAnnotations::with_title(title)
            .read_only(read_only)
            .destructive(destructive)
            .idempotent(idempotent)
            .open_world(false),
    )
}

const KEY: &str = "A ticket key such as T-3 (any case). The number alone identifies the ticket, so a key with another type's prefix still finds it.";
const UUID: &str = "The id (a UUID) that the server returned.";

/// `schema` plus a required string `field` described by `description`.
fn with(mut schema: Value, field: &str, description: &str) -> Value {
    schema["properties"][field] = json!({ "type": "string", "description": description });
    schema["required"]
        .as_array_mut()
        .unwrap()
        .push(json!(field));
    schema
}

/// create_task's schema with a required parent_key in place of parent.
fn child_schema() -> Value {
    let mut schema = entity_schema(Kind::Task, true);
    schema["properties"]
        .as_object_mut()
        .unwrap()
        .remove("parent");
    with(
        schema,
        "parent_key",
        "The parent goal's or task's key, such as T-2.",
    )
}

fn key_schema() -> Value {
    with(object_schema(json!({}), &[]), "key", KEY)
}

fn id_schema() -> Value {
    with(object_schema(json!({}), &[]), "id", UUID)
}

const SPACE_FILTER: &str = "Only tickets whose effective spaces (their own plus every ancestor's) include this space, case-insensitively.";

fn tools() -> Vec<Tool> {
    let empty = object_schema(json!({}), &[]);
    let space = json!({ "type": "string", "description": SPACE_FILTER });
    let step = entity_schema(Kind::Step, true);
    let key = json!({ "type": "string", "description": KEY });
    let mut tools = vec![
        tool("get_version", "Get the server version.", empty.clone()),
        tool(
            "get_focus",
            "Get today's due steps, routines and pinned steps, optionally filtered by step environment (env_id, an environment's id). Compact routines carry today's effective value. Set compact to false for counts, routine week history and upcoming steps. Routine history is {from, to, value} runs of consecutive success or fail days, never in the future; days outside the runs are skipped, except that an unrecorded today is pending when scheduled_today is true. Routines are grouped by parent; a group's parent is null for a routine without one.",
            object_schema(
                json!({
                    "env_id": { "type": "string" },
                    "show_done": { "type": "boolean", "default": false },
                    "compact": { "type": "boolean", "default": true },
                }),
                &[],
            ),
        ),
        tool(
            "get_backlog",
            "List tasks in backlog status, in the general backlog and each named list, in display order. A task whose parent task is also in backlog is left out; its parent's row stands for it.",
            object_schema(json!({ "space": space }), &[]),
        ),
        tool(
            "list_goals",
            "List goals by status with progress and descendant counts.",
            empty.clone(),
        ),
        tool(
            "list_routines",
            "List routines by status with their schedule, scheduled_today, streak and this week's history as {from, to, value} runs of consecutive success or fail days, never in the future. Days outside the runs are skipped, except that an unrecorded today is pending when scheduled_today is true.",
            empty.clone(),
        ),
        tool(
            "list_environments",
            "List environment ids and names for tagging steps or filtering Focus.",
            empty.clone(),
        ),
        tool(
            "list_spaces",
            "List spaces in use, most used first. count is the tickets that set the space themselves; inherited_count is those that only inherit it from an ancestor.",
            empty,
        ),
        tool(
            "get_item",
            "Get a goal, task or routine by key (such as T-3) with its details, including spaces (its own), effective_spaces (its own plus every ancestor's), breadcrumb, children of a goal or task (in their manual order, child tasks with their own children), task steps or routine history. A task's progress counts its own steps plus a unit per child task that isn't cancelled: a done child counts as complete, an empty one as one open unit; a goal's counts its child goals and tasks the same way. Tickets list their links as {id, type, label, item}, where type and label read from this ticket's side (blocked_by: \"is blocked by\" item). A routine's days are the last five weeks as {from, to, value} runs of consecutive success or fail days, never in the future. Days outside the runs are skipped, except that an unrecorded today is pending when scheduled_today is true.",
            key_schema(),
        ),
        tool(
            "search_tasks",
            "Search only open tasks by name. An empty query returns up to 20 open tasks, most recently updated first.",
            object_schema(json!({ "q": { "type": "string" }, "space": space }), &["q"]),
        ),
        tool(
            "search",
            "Semantic search by meaning (EmbeddingGemma, multilingual) over goals, tasks, routines, steps and comments. Returns only relevant matches; an empty result means nothing related exists. A key such as T-3 in the query returns that ticket first, with exact: true and score 1, whatever the other filters; this works even while semantic search is disabled or warming up. Use get_outline to browse instead. Hits are ranked by cosine score and carry kind, key (tickets) or id (steps and comments), name (text for steps and comments), status, path ({kind, key, name} from the root ticket down to the direct parent), spaces (effective: the hit's own plus every ancestor's) and score; comments also carry their parent ticket. Done, cancelled and accomplished tickets, done or skipped steps, and anything under them are left out unless include_done is true. Returns an error while the index warms up, or when the server has not accepted the Gemma terms.",
            object_schema(
                json!({
                    "query": { "type": "string" },
                    "kinds": { "type": "array", "items": { "type": "string", "enum": search::KINDS } },
                    "limit": { "type": "integer", "default": 10, "minimum": 1, "maximum": 50 },
                    "min_score": { "type": "number", "default": search::DEFAULT_MIN_SCORE, "description": "Minimum cosine score, clamped to 0–1. Use 0 for raw ranked matches." },
                    "include_done": { "type": "boolean", "default": false },
                    "space": space,
                }),
                &["query"],
            ),
        ),
        tool(
            "get_outline",
            "Get the whole hierarchy, or the subtree under the ticket key root, as compact indented text with children in their manual order. Lines are indented two spaces per level. Tickets read <key> <name> [status], such as T-19 Register for telc [todo]; routines add their schedule, as in R-56 Stretch (every day) [building]; steps read S <id> <text> [status]. Tasks (with their subtrees) and routines without a parent are listed under \"No goal\". steps adds steps under tasks, after their child tickets. Done, cancelled and accomplished tickets and done or skipped steps are hidden with their subtrees unless include_done is true. space keeps only subtrees in that space: a ticket that sets it keeps its whole subtree, and its ancestors outside the space stay as context lines ending in \"(outside space)\".",
            object_schema(
                json!({
                    "include_done": { "type": "boolean", "default": false },
                    "steps": { "type": "boolean", "default": false },
                    "root": key,
                    "space": space,
                }),
                &[],
            ),
        ),
        tool(
            "get_hierarchy",
            "Get the parent chain of a ticket (by key), step or comment (by id) found via search, get_focus or get_item, as text in get_outline's notation: one line per ancestor from the root down to the row itself. For a comment the chain ends with its ticket, then a line C <id> comment: <start of the body>.",
            object_schema(
                json!({ "key": key, "id": { "type": "string", "description": "A step's or comment's id, in place of key." } }),
                &[],
            ),
        ),
        tool(
            "create_goal",
            "Create a goal with an optional status, sidebar pin, labels and spaces.",
            entity_schema(Kind::Goal, true),
        ),
        tool(
            "create_task",
            "Create a task with an optional deadline (YYYY-MM-DD) and backlog list. Status defaults to backlog, or todo when pinned. Set parent to a goal's or task's key, or null for a standalone task.",
            entity_schema(Kind::Task, true),
        ),
        tool(
            "create_child",
            "Create a task under the goal or task parent_key names, at the end of its children. Takes the same fields as create_task except parent.",
            child_schema(),
        ),
        tool(
            "attach_child",
            "Move the ticket key names under the ticket parent_key names, at the end of its children. A goal's parent must be a goal; a task's or routine's a goal or a task. A ticket can't move under itself or its own descendants.",
            with(
                key_schema(),
                "parent_key",
                "The new parent's key, such as T-2.",
            ),
        ),
        tool(
            "detach_parent",
            "Make the ticket key names top-level, with no parent. Routines always need a parent, so move one with attach_child instead.",
            key_schema(),
        ),
        tool(
            "create_routine",
            "Create a routine under a goal or task given by its key in parent. Status defaults to building. An optional schedule uses ISO weekdays and a YYYY-MM-DD anchor date.",
            entity_schema(Kind::Routine, true),
        ),
        tool(
            "add_step",
            "Append one step to the task task_key names. Set due in YYYY-MM-DD or null, and use environment_ids to assign its environment set.",
            with(step.clone(), "task_key", KEY),
        ),
        tool(
            "add_steps",
            "Append steps to a task in array order as one transaction. Each step takes the same fields as add_step except task_key, which is supplied once for the batch.",
            with(
                object_schema(
                    json!({ "steps": { "type": "array", "items": step } }),
                    &["steps"],
                ),
                "task_key",
                KEY,
            ),
        ),
        tool(
            "list_comments",
            "List Markdown comments on a ticket, newest first.",
            key_schema(),
        ),
        tool(
            "add_comment",
            "Add a Markdown comment to a ticket.",
            with(key_schema(), "body", "Markdown text."),
        ),
        tool(
            "edit_comment",
            "Replace a comment's Markdown body by comment id.",
            with(entity_schema(Kind::Comment, false), "id", UUID),
        ),
        tool(
            "delete_comment",
            "Delete a single comment by id. Returns {id, deleted: true}.",
            id_schema(),
        ),
        tool(
            "tick_routine",
            "Set a routine tick to success or fail, or use skip to delete the record. The YYYY-MM-DD date defaults to today. Returns {date, value, streak}: the effective value for that date and the updated streak.",
            with(
                object_schema(
                    json!({
                        "date": { "type": "string", "format": "date" },
                        "value": { "type": "string", "enum": writes::TICK_VALUES },
                    }),
                    &["value"],
                ),
                "key",
                "The routine's key, such as R-4.",
            ),
        ),
        tool(
            "reorder_children",
            "Set the manual order of a goal's or task's direct children. Name the parent by parent_key and list each child of the kinds you want to reorder exactly once, in the new order. Children of omitted kinds keep their slots. A task's steps keep their own order.",
            object_schema(
                json!({
                    "parent_key": { "type": "string", "description": "The goal's or task's key, such as T-2." },
                    "keys": { "type": "array", "items": { "type": "string" } },
                }),
                &["parent_key", "keys"],
            ),
        ),
        tool(
            "add_link",
            &format!(
                "Link two tickets by key, in any combination, and return the link as from reads it: {{id, type, label, item}}. type reads from the from side: {}. An inverse type is stored as its counterpart the other way round, so either side shows the link. Linking the same pair again returns the existing link. get_item lists a ticket's links.",
                links::TYPES
                    .iter()
                    .map(|t| if t.inverse == t.name {
                        format!("{} (either way)", t.name)
                    } else {
                        format!(
                            "{} (from {} to), {} (from {} to)",
                            t.name, t.label, t.inverse, t.inverse_label
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            object_schema(
                json!({ "type": { "type": "string", "enum": links::names() }, "from": key, "to": key }),
                &["type", "from", "to"],
            ),
        ),
        tool(
            "delete_link",
            "Delete a link by the id that get_item or add_link returns. Deleting a ticket deletes its links. Returns {id, deleted: true}.",
            id_schema(),
        ),
        tool(
            "delete_item",
            "Permanently delete a ticket by key and return {key, deleted: true}. A ticket that still has child tickets can only be deleted once they have been moved or deleted. Everything the ticket owns goes with it: steps and their environment assignments, comments, ticks, labels, spaces, links and its backlog place.",
            key_schema(),
        ),
        tool(
            "delete_step",
            "Permanently delete a step by id, with its environment assignments. Returns {id, deleted: true}.",
            id_schema(),
        ),
    ];
    tools.extend(UPDATES.iter().map(|&(name, kind, description)| {
        let schema = entity_schema(kind, false);
        let schema = if kind == Kind::Step {
            with(schema, "id", UUID)
        } else {
            with(schema, "key", KEY)
        };
        tool(name, description, schema)
    }));
    tools
}

fn optional<T: DeserializeOwned>(args: &Value, key: &str, expected: &str) -> Result<Option<T>> {
    if args[key].is_null() {
        return Ok(None);
    }
    argument(args, key, expected).map(Some)
}

/// The optional `space` filter; blank means none.
fn space_arg(args: &Value) -> Result<Option<String>> {
    Ok(optional::<String>(args, "space", "a string")?
        .map(|space| space.split_whitespace().collect::<Vec<_>>().join("-"))
        .filter(|space| !space.is_empty()))
}

/// Removes `field` from `args` and returns it as a string.
fn take(args: &mut Value, field: &str, expected: &str) -> Result<String> {
    let value = args
        .as_object_mut()
        .and_then(|args| args.remove(field))
        .unwrap_or_default();
    writes::argument(&json!({ field: value }), field, expected)
}

impl Mcp {
    /// The ticket the key in `field` names, if its type is one of `allowed`; `field` is
    /// removed from `args`.
    async fn ticket(
        &self,
        args: &mut Value,
        field: &str,
        what: &str,
        allowed: &[Kind],
    ) -> Result<TicketRef> {
        let key = take(args, field, "a key such as T-3")?;
        db::resolve(&mut *self.0.acquire().await?, &key, what, allowed).await
    }

    async fn call(&self, name: &str, mut args: Value) -> Result<Value> {
        let pool = &self.0;
        if let Some(&(_, kind, _)) = UPDATES.iter().find(|&&(tool, _, _)| tool == name) {
            let id = if kind == Kind::Step {
                take(&mut args, "id", "a string")?
            } else {
                self.ticket(&mut args, "key", name, &[kind]).await?.id
            };
            return writes::update(pool, kind, &id, args).await;
        }
        let id = || argument::<String>(&args, "id", "a string");
        match name {
            "get_version" => Ok(json!({ "version": crate::VERSION })),
            "get_focus" => {
                pages::focus(
                    pool,
                    optional::<String>(&args, "env_id", "a string")?.as_deref(),
                    optional::<bool>(&args, "show_done", "a boolean")?.unwrap_or_default(),
                    optional::<bool>(&args, "compact", "a boolean")?.unwrap_or(true),
                )
                .await
            }
            "get_backlog" => pages::backlog(pool, space_arg(&args)?.as_deref()).await,
            "list_spaces" => pages::spaces(pool).await,
            "list_goals" => pages::goals(pool).await,
            "list_routines" => pages::routines(pool).await,
            "list_environments" => {
                let environments = db::environments(pool)
                    .await?
                    .into_iter()
                    .map(|env| json!({ "id": env.id, "name": env.name }))
                    .collect::<Vec<_>>();
                Ok(json!(environments))
            }
            "get_item" => {
                let ticket = self.ticket(&mut args, "key", name, TICKETS).await?;
                pages::detail(pool, &ticket).await
            }
            "search_tasks" => {
                let q = argument::<String>(&args, "q", "a string")?;
                pages::search_tasks(pool, &q, space_arg(&args)?.as_deref()).await
            }
            "search" => {
                let query = argument::<String>(&args, "query", "a string")?;
                if query.trim().is_empty() {
                    return Err(Error::required("query"));
                }
                let kinds = optional::<Vec<String>>(&args, "kinds", "an array of strings")?
                    .unwrap_or_default()
                    .iter()
                    .map(|kind| Kind::parse(kind, " for search", search::KINDS))
                    .collect::<Result<Vec<_>>>()?;
                let limit =
                    optional::<usize>(&args, "limit", "an integer from 1 to 50")?.unwrap_or(10);
                if !(1..=50).contains(&limit) {
                    return Err(Error::expected("limit", "an integer from 1 to 50"));
                }
                let include_done =
                    optional(&args, "include_done", "a boolean")?.unwrap_or_default();
                let min_score = optional::<f64>(&args, "min_score", "a number")?;
                let space = space_arg(&args)?;
                self.1
                    .search(
                        pool,
                        &query,
                        &kinds,
                        limit,
                        include_done,
                        min_score,
                        space.as_deref(),
                    )
                    .await
            }
            "get_outline" => {
                let root = match args["root"].is_null() {
                    true => None,
                    false => Some(self.ticket(&mut args, "root", "root", TICKETS).await?),
                };
                let include_done =
                    optional(&args, "include_done", "a boolean")?.unwrap_or_default();
                let steps = optional(&args, "steps", "a boolean")?.unwrap_or_default();
                search::outline(
                    pool,
                    root,
                    include_done,
                    steps,
                    space_arg(&args)?.as_deref(),
                )
                .await
                .map(Value::String)
            }
            "get_hierarchy" => {
                if args["key"].is_null() {
                    if args["id"].is_null() {
                        return Err(Error::invalid(
                            "Pass key (such as T-3), or the id of a step or comment",
                        ));
                    }
                    return search::hierarchy(pool, None, &id()?)
                        .await
                        .map(Value::String);
                }
                let ticket = self.ticket(&mut args, "key", name, TICKETS).await?;
                (search::hierarchy(pool, Some(ticket.kind), &ticket.id).await).map(Value::String)
            }
            "create_goal" => writes::create(pool, Kind::Goal, args).await,
            "create_task" => writes::create(pool, Kind::Task, args).await,
            "create_routine" => writes::create(pool, Kind::Routine, args).await,
            "create_child" => {
                let parent = take(&mut args, "parent_key", "a key such as T-2")?;
                if args.get("parent").is_some() {
                    return Err(Error::invalid("Unknown field parent; use parent_key"));
                }
                args["parent"] = json!(parent);
                writes::create(pool, Kind::Task, args).await
            }
            "attach_child" | "detach_parent" => {
                let ticket = self.ticket(&mut args, "key", name, TICKETS).await?;
                let parent = if name == "attach_child" {
                    json!(take(&mut args, "parent_key", "a key such as T-2")?)
                } else if ticket.kind == Kind::Routine {
                    return Err(Error::invalid(
                        "Routines need a parent; use attach_child to move one instead",
                    ));
                } else {
                    Value::Null
                };
                if let Some(field) = args.as_object().and_then(|args| args.keys().next()) {
                    return Err(Error::invalid(format!("Unknown field {field}")));
                }
                writes::update(pool, ticket.kind, &ticket.id, json!({ "parent": parent })).await
            }
            "add_step" => {
                let task = self
                    .ticket(&mut args, "task_key", name, &[Kind::Task])
                    .await?;
                writes::add_step(pool, &task, args).await
            }
            "add_steps" => {
                let task = self
                    .ticket(&mut args, "task_key", name, &[Kind::Task])
                    .await?;
                let steps = argument(&args, "steps", "an array of step objects")?;
                Ok(json!(writes::add_steps(pool, &task, steps).await?))
            }
            "list_comments" => {
                let ticket = self.ticket(&mut args, "key", name, TICKETS).await?;
                Ok(json!(db::comments(pool, &ticket).await?))
            }
            "add_comment" => {
                let ticket = self.ticket(&mut args, "key", name, TICKETS).await?;
                writes::add_comment(pool, &ticket, args).await
            }
            "edit_comment" => {
                writes::update(pool, Kind::Comment, &id()?, json!({ "body": args["body"] })).await
            }
            "delete_item" => {
                let key = take(&mut args, "key", "a key such as T-3")?;
                let mut conn = pool.acquire().await?;
                let ticket = db::find_key(&mut conn, &key).await?;
                let key = db::entity(&mut conn, ticket.kind, &ticket.id).await?["key"].clone();
                drop(conn);
                writes::delete(pool, ticket.kind, &ticket.id).await?;
                Ok(json!({ "key": key, "deleted": true }))
            }
            "delete_step" | "delete_comment" => {
                let kind = if name == "delete_step" {
                    Kind::Step
                } else {
                    Kind::Comment
                };
                writes::delete(pool, kind, &id()?).await?;
                Ok(json!({ "id": id()?, "deleted": true }))
            }
            "add_link" => links::create(pool, args).await,
            "delete_link" => {
                links::delete(pool, &id()?).await?;
                Ok(json!({ "id": id()?, "deleted": true }))
            }
            "reorder_children" => {
                let parent = self
                    .ticket(&mut args, "parent_key", "parent_key", PARENTS)
                    .await?;
                writes::reorder_children(pool, &parent, &args).await?;
                pages::detail(pool, &parent).await.map(|detail| {
                    let children = detail["children"].as_array().unwrap().iter();
                    let children = children
                        .map(|c| json!({ "kind": c["kind"], "key": c["key"], "name": c["name"] }));
                    json!({ "children": children.collect::<Vec<_>>() })
                })
            }
            "tick_routine" => {
                let day = optional::<String>(&args, "date", "a string")?
                    .map(|value| writes::date("date", &value))
                    .transpose()?;
                let value: String = argument(&args, "value", "a string")?;
                let key: String = argument(&args, "key", "a key such as R-4")?;
                let result = writes::tick(pool, &key, day, &value).await?;
                Ok(json!({
                    "date": result.tick.date, "value": result.tick.value, "streak": result.streak,
                }))
            }
            _ => Err(Error::invalid(format!("Unknown tool {name}"))),
        }
    }
}

/// MCP output only: routine tick records (`days`, `week`) become `{from, to, value}` runs of consecutive
/// dates. REST keeps the sparse records.
fn compact_days(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(compact_days),
        Value::Object(map) => {
            for (key, value) in map.iter_mut() {
                match (key.as_str(), value) {
                    ("days" | "week", value @ Value::Array(_)) => *value = runs(value),
                    (_, value) => compact_days(value),
                }
            }
        }
        _ => {}
    }
}

fn runs(days: &Value) -> Value {
    let mut runs = Vec::<(NaiveDate, NaiveDate, &Value)>::new();
    for day in days.as_array().into_iter().flatten() {
        let date = day["date"]
            .as_str()
            .and_then(|date| date.parse().ok())
            .expect("routine days carry dates");
        match runs.last_mut() {
            Some((_, to, value)) if *value == &day["value"] && to.succ_opt() == Some(date) => {
                *to = date
            }
            _ => runs.push((date, date, &day["value"])),
        }
    }
    json!(
        runs.into_iter()
            .map(|(from, to, value)| json!({ "from": from, "to": to, "value": value }))
            .collect::<Vec<_>>()
    )
}

impl ServerHandler for Mcp {
    fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
        Cow::Borrowed(&[ProtocolVersion::V_2026_07_28])
    }

    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("goaliath", crate::VERSION))
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> std::result::Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(tools()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> std::result::Result<CallToolResponse, ErrorData> {
        let result = self
            .call(
                &request.name,
                Value::Object(request.arguments.unwrap_or_default()),
            )
            .await
            .map(|mut value| {
                compact_days(&mut value);
                value
            });
        Ok(match result {
            Ok(Value::String(text)) => CallToolResult::success(vec![ContentBlock::text(text)]),
            Ok(value) => CallToolResult::success(vec![ContentBlock::text(value.to_string())]),
            Err(error) => CallToolResult::error(vec![ContentBlock::text(error.1)]),
        }
        .into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::{
        SqlitePool,
        sqlite::{SqliteConnectOptions, SqlitePoolOptions},
    };

    async fn mcp() -> Mcp {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                SqliteConnectOptions::new()
                    .in_memory(true)
                    .foreign_keys(true),
            )
            .await
            .unwrap();
        db::migrate(&pool).await.unwrap();
        Mcp(pool, Default::default())
    }

    fn pool(mcp: &Mcp) -> &SqlitePool {
        &mcp.0
    }

    #[test]
    fn tool_list_has_annotations() {
        let result = serde_json::to_value(ListToolsResult::with_all_items(tools())).unwrap();
        let tools = result["tools"].as_array().unwrap();
        let read_only = [
            "get_version",
            "get_focus",
            "get_backlog",
            "list_goals",
            "list_routines",
            "list_environments",
            "get_item",
            "search_tasks",
            "list_comments",
            "search",
            "get_outline",
            "get_hierarchy",
            "list_spaces",
        ];
        let additive = [
            "create_goal",
            "create_task",
            "create_child",
            "create_routine",
            "add_step",
            "add_steps",
            "add_comment",
        ];
        let modifying = [
            "update_goal",
            "update_task",
            "update_routine",
            "update_step",
            "edit_comment",
            "tick_routine",
            "reorder_children",
            "attach_child",
            "detach_parent",
            "add_link",
        ];
        let destructive = [
            "delete_item",
            "delete_step",
            "delete_comment",
            "delete_link",
        ];
        assert_eq!(tools.len(), 34);
        for tool in tools {
            let name = tool["name"].as_str().unwrap();
            let annotations = &tool["annotations"];
            assert!(!annotations["title"].as_str().unwrap().is_empty(), "{name}");
            assert_eq!(
                annotations["readOnlyHint"],
                read_only.contains(&name),
                "{name}"
            );
            assert_eq!(
                annotations["destructiveHint"],
                destructive.contains(&name),
                "{name}"
            );
            assert_eq!(
                annotations["idempotentHint"],
                !additive.contains(&name),
                "{name}"
            );
            assert_eq!(annotations["openWorldHint"], false, "{name}");
            assert!(
                read_only.contains(&name)
                    || additive.contains(&name)
                    || modifying.contains(&name)
                    || destructive.contains(&name),
                "{name}"
            );
        }
    }

    #[test]
    fn labels_and_spaces_are_offered_on_every_ticket_create_and_update_tool() {
        for tool in tools() {
            let properties = tool.input_schema["properties"].as_object().unwrap();
            let has_labels = properties.contains_key("labels");
            assert_eq!(
                properties.contains_key("spaces"),
                has_labels,
                "{}",
                tool.name
            );
            let expected = tool.name == "create_child"
                || ["goal", "task", "routine"].iter().any(|kind| {
                    tool.name == format!("create_{kind}") || tool.name == format!("update_{kind}")
                });
            assert_eq!(has_labels, expected, "{}", tool.name);
        }
    }

    #[tokio::test]
    async fn get_version_returns_server_version() {
        let pool = SqlitePoolOptions::new()
            .connect_lazy("sqlite::memory:")
            .unwrap();
        let result = Mcp(pool, Default::default())
            .call("get_version", json!({}))
            .await
            .unwrap();
        assert_eq!(result, json!({ "version": crate::VERSION }));
    }

    #[tokio::test]
    async fn links_take_keys_and_show_on_get_item() {
        let mcp = mcp().await;
        let call = async |name: &str, args: Value| mcp.call(name, args).await;
        call("create_goal", json!({ "name": "Goal" }))
            .await
            .unwrap(); // G-1
        call("create_task", json!({ "name": "Task" }))
            .await
            .unwrap(); // T-2
        call("create_routine", json!({ "name": "R", "parent": "G-1" }))
            .await
            .unwrap(); // R-3

        let link = call(
            "add_link",
            json!({ "type": "blocked_by", "from": "g-1", "to": "T-2" }),
        )
        .await
        .unwrap();
        assert_eq!(
            (&link["label"], &link["item"]["key"]),
            (&json!("is blocked by"), &json!("T-2"))
        );
        let item = call("get_item", json!({ "key": "T-2" })).await.unwrap();
        assert_eq!(item["links"][0]["type"], "blocks");
        assert_eq!(item["links"][0]["item"]["key"], "G-1");

        call(
            "add_link",
            json!({ "type": "blocks", "from": "T-2", "to": "R-3" }),
        )
        .await
        .unwrap();
        let routine = call("get_item", json!({ "key": "R-3" })).await.unwrap();
        assert_eq!(routine["links"][0]["item"]["key"], "T-2");
        let missing = call(
            "add_link",
            json!({ "type": "blocks", "from": "T-2", "to": "T-9" }),
        )
        .await;
        assert_eq!(missing.unwrap_err().1, "T-9 not found");

        let deleted = call("delete_link", json!({ "id": link["id"] }))
            .await
            .unwrap();
        assert_eq!(deleted, json!({ "id": link["id"], "deleted": true }));
        let item = call("get_item", json!({ "key": "G-1" })).await.unwrap();
        assert_eq!(item["links"], json!([]));
    }

    #[tokio::test]
    async fn environment_and_focus_outputs() {
        let mcp = mcp().await;
        let focus = pages::focus(pool(&mcp), None, false, false).await.unwrap();
        let environments = mcp.call("list_environments", json!({})).await.unwrap();
        let names = environments
            .as_array()
            .unwrap()
            .iter()
            .map(|env| {
                assert_eq!(env.as_object().unwrap().len(), 2);
                assert!(uuid::Uuid::parse_str(env["id"].as_str().unwrap()).is_ok());
                env["name"].as_str().unwrap()
            })
            .collect::<Vec<_>>();
        assert_eq!(names, ["Home", "Computer", "Phone", "Town"]);
        assert_eq!(
            mcp.call("get_focus", json!({ "compact": false }))
                .await
                .unwrap(),
            focus
        );
        let home = &environments[0]["id"];
        mcp.call("get_focus", json!({ "env_id": home }))
            .await
            .unwrap();
        for field in ["icon", "color"] {
            assert!(!environments.to_string().contains(&format!("\"{field}\":")));
        }
    }

    #[tokio::test]
    async fn labels_round_trip_through_tools() {
        let mcp = mcp().await;
        let pool = pool(&mcp);
        let call = async |name: &str, args: Value| mcp.call(name, args).await;

        let task = call(
            "create_task",
            json!({ "name": "Task", "labels": ["  Deep  work ", "deep-WORK", "Health"] }),
        )
        .await
        .unwrap(); // T-1
        assert_eq!(task["labels"], json!(["Deep-work", "Health"]));

        let goal = call(
            "create_goal",
            json!({ "name": "Goal", "labels": ["health"] }),
        )
        .await
        .unwrap(); // G-2
        assert_eq!(goal["labels"], json!(["Health"]), "first-seen casing wins");
        assert!(goal.get("color").is_none());
        call(
            "create_task",
            json!({ "name": "Project", "parent": "G-2", "labels": ["paperwork"] }),
        )
        .await
        .unwrap(); // T-3
        let routine = call(
            "create_routine",
            json!({ "name": "R", "parent": "G-2", "labels": ["health"] }),
        )
        .await
        .unwrap(); // R-4
        assert_eq!(routine["labels"], json!(["Health"]));

        let detail = call("get_item", json!({ "key": "G-2" })).await.unwrap();
        assert_eq!(detail["labels"], json!(["Health"]));
        assert_eq!(detail["children"][0]["labels"], json!(["paperwork"]));
        let goals = call("list_goals", json!({})).await.unwrap();
        assert_eq!(goals["groups"][0]["goals"][0]["labels"], json!(["Health"]));
        let backlog = call("get_backlog", json!({})).await.unwrap();
        assert_eq!(
            backlog["general"][0]["labels"],
            json!(["Deep-work", "Health"])
        );
        assert_eq!(backlog["general"][1]["labels"], json!(["paperwork"]));

        let suggestions = pages::search_labels(pool, "", None).await.unwrap();
        assert_eq!(
            suggestions,
            json!([
                { "name": "Health", "count": 3 },
                { "name": "Deep-work", "count": 1 },
                { "name": "paperwork", "count": 1 },
            ])
        );

        let task = call("update_task", json!({ "key": "T-1", "labels": [] }))
            .await
            .unwrap();
        assert_eq!(task["labels"], json!([]));
        let labels: Vec<String> = sqlx::query_scalar("SELECT name FROM labels ORDER BY name")
            .fetch_all(pool)
            .await
            .unwrap();
        assert_eq!(labels, ["Health", "paperwork"], "unused labels are dropped");

        let deleted = call("delete_item", json!({ "key": "t-3" })).await.unwrap();
        assert_eq!(deleted, json!({ "key": "T-3", "deleted": true }));
        assert_eq!(
            pages::search_labels(pool, "pap", None).await.unwrap(),
            json!([])
        );

        for (labels, message) in [
            (json!([" "]), "labels must not be empty"),
            (json!("health"), "labels must be an array of strings"),
            (
                json!(["x".repeat(51)]),
                "labels must be at most 50 characters",
            ),
        ] {
            let error = call("update_routine", json!({ "key": "R-4", "labels": labels }))
                .await
                .unwrap_err();
            assert_eq!(error.1, message);
        }
    }

    #[tokio::test]
    async fn spaces_round_trip_and_filter_through_tools() {
        let mcp = mcp().await;
        let pool = pool(&mcp);
        let call = async |name: &str, args: Value| mcp.call(name, args).await;

        let goal = call(
            "create_goal",
            json!({ "name": "Homelab", "spaces": [" Home  lab "] }),
        )
        .await
        .unwrap(); // G-1
        assert_eq!(goal["spaces"], json!(["Home-lab"]));
        call("create_task", json!({ "name": "Proxy", "parent": "G-1" }))
            .await
            .unwrap(); // T-2
        let task = call(
            "create_child",
            json!({ "name": "Launcher icons", "parent_key": "T-2", "spaces": ["android", "HOME-LAB"] }),
        )
        .await
        .unwrap(); // T-3
        assert_eq!(
            task["spaces"],
            json!(["android", "Home-lab"]),
            "first casing wins"
        );
        call(
            "create_task",
            json!({ "name": "Mop", "spaces": ["household"] }),
        )
        .await
        .unwrap(); // T-4
        let routine = call(
            "create_routine",
            json!({ "name": "Backups", "parent": "G-1", "spaces": ["ops"] }),
        )
        .await
        .unwrap(); // R-5
        assert_eq!(routine["spaces"], json!(["ops"]));

        let item = call("get_item", json!({ "key": "T-3" })).await.unwrap();
        assert_eq!(item["effective_spaces"], json!(["android", "Home-lab"]));
        let item = call("get_item", json!({ "key": "T-2" })).await.unwrap();
        assert_eq!(item["spaces"], json!([]));
        assert_eq!(item["effective_spaces"], json!(["Home-lab"]));
        assert_eq!(item["inherited_spaces"][0]["from"]["key"], "G-1");
        let item = call("get_item", json!({ "key": "R-5" })).await.unwrap();
        assert_eq!(item["effective_spaces"], json!(["Home-lab", "ops"]));

        assert_eq!(
            call("list_spaces", json!({})).await.unwrap(),
            json!([
                { "name": "Home-lab", "count": 2, "inherited_count": 2 },
                { "name": "android", "count": 1, "inherited_count": 0 },
                { "name": "household", "count": 1, "inherited_count": 0 },
                { "name": "ops", "count": 1, "inherited_count": 0 },
            ])
        );

        let names = |value: Value| {
            (value.as_array().unwrap().iter())
                .map(|t| t["name"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        let tasks = call("search_tasks", json!({ "q": "", "space": "home lab" }))
            .await
            .unwrap();
        let mut tasks = names(tasks);
        tasks.sort();
        assert_eq!(tasks, ["Launcher icons", "Proxy"]);
        let backlog = call("get_backlog", json!({ "space": "home-lab" }))
            .await
            .unwrap();
        assert_eq!(
            names(backlog["general"].clone()),
            ["Proxy"],
            "the parent's row stands for its backlog child"
        );

        call("update_task", json!({ "key": "T-4", "spaces": [] }))
            .await
            .unwrap();
        let spaces: Vec<String> = sqlx::query_scalar("SELECT name FROM spaces ORDER BY name")
            .fetch_all(pool)
            .await
            .unwrap();
        assert_eq!(
            spaces,
            ["android", "Home-lab", "ops"],
            "unused spaces are dropped"
        );
        let error = call("update_goal", json!({ "key": "G-1", "spaces": [""] }))
            .await
            .unwrap_err();
        assert_eq!(error.1, "spaces must not be empty");
    }

    #[tokio::test]
    async fn reorder_children_sets_a_shared_order() {
        let mcp = mcp().await;
        let call = async |name: &str, args: Value| mcp.call(name, args).await;
        call("create_goal", json!({ "name": "G" })).await.unwrap(); // G-1
        call("create_task", json!({ "name": "P", "parent": "G-1" }))
            .await
            .unwrap(); // T-2
        call("create_task", json!({ "name": "T", "parent": "G-1" }))
            .await
            .unwrap(); // T-3
        call("create_routine", json!({ "name": "R", "parent": "G-1" }))
            .await
            .unwrap(); // R-4
        let keys = async |parent: &str| {
            call("get_item", json!({ "key": parent })).await.unwrap()["children"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c["key"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            keys("G-1").await,
            ["T-2", "T-3", "R-4"],
            "new tickets go at the end"
        );

        let args = json!({ "parent_key": "g-1", "keys": ["R-4", "t-3", "T-2"] });
        let result = call("reorder_children", args.clone()).await.unwrap();
        assert_eq!(
            result["children"][0],
            json!({ "kind": "routine", "key": "R-4", "name": "R" })
        );
        call("reorder_children", args).await.unwrap();
        assert_eq!(keys("G-1").await, ["R-4", "T-3", "T-2"]);
        call("create_task", json!({ "name": "Later", "parent": "G-1" }))
            .await
            .unwrap(); // T-5
        assert_eq!(keys("G-1").await, ["R-4", "T-3", "T-2", "T-5"]);

        // Moving a task under another task appends it there and drops it from the goal.
        call("create_task", json!({ "name": "Sub", "parent": "T-2" }))
            .await
            .unwrap(); // T-6
        call("update_task", json!({ "key": "T-5", "parent": "T-2" }))
            .await
            .unwrap();
        assert_eq!(keys("T-2").await, ["T-6", "T-5"]);

        let every =
            "keys must contain every child of the goal for the submitted kinds exactly once";
        for (keys, message) in [
            (json!(["T-3"]), every),
            (json!(["R-4", "T-3", "T-3"]), every),
            (json!(["R-4", "T-3", "T-6"]), every),
            (json!(["R-4", "T-3", "T-99"]), "T-99 not found"),
            (json!("nope"), "keys must be an array of keys"),
        ] {
            let error = call(
                "reorder_children",
                json!({ "parent_key": "G-1", "keys": keys }),
            )
            .await
            .unwrap_err();
            assert_eq!(error.1, message);
        }
        call(
            "reorder_children",
            json!({ "parent_key": "t-2", "keys": ["T-5", "T-6"] }),
        )
        .await
        .unwrap();
        assert_eq!(keys("T-2").await, ["T-5", "T-6"]);
        let error = call(
            "reorder_children",
            json!({ "parent_key": "R-4", "keys": [] }),
        )
        .await
        .unwrap_err();
        assert_eq!(
            error.1,
            "R-4 is a routine, but parent_key needs a goal or task"
        );
    }

    #[tokio::test]
    async fn keys_name_tickets_in_tools() {
        let mcp = mcp().await;
        let call = async |name: &str, args: Value| mcp.call(name, args).await;
        let goal = call("create_goal", json!({ "name": "G" })).await.unwrap();
        assert_eq!(goal["key"], "G-1");
        assert!(goal.get("id").is_none(), "tickets show keys, not ids");
        let routine = call("create_routine", json!({ "name": "R", "parent": "G-1" }))
            .await
            .unwrap();
        assert_eq!(routine["key"], "R-2", "routines share the numbers");
        let task = call("create_task", json!({ "name": "T", "parent": "G-1" }))
            .await
            .unwrap();
        assert_eq!(task["key"], "T-3");

        let item = call("get_item", json!({ "key": "t-3" })).await.unwrap();
        assert_eq!(item["key"], "T-3");
        assert_eq!(
            item["breadcrumb"],
            json!([{ "kind": "goal", "key": "G-1", "name": "G" }])
        );
        let goal = call("get_item", json!({ "key": "G-1" })).await.unwrap();
        assert_eq!(goal["children"][0]["key"], "R-2");
        call("add_comment", json!({ "key": "R-2", "body": "hi" }))
            .await
            .unwrap();
        let comments = call("list_comments", json!({ "key": "r-2" }))
            .await
            .unwrap();
        assert_eq!(comments[0]["body"], "hi");
        let comment = comments[0]["id"].clone();
        let hierarchy = call("get_hierarchy", json!({ "id": comment }))
            .await
            .unwrap();
        assert_eq!(
            hierarchy,
            json!(format!(
                "G-1 G [backlog]\n  R-2 R (every day) [building]\n    C {} comment: hi",
                comment.as_str().unwrap()
            ))
        );
        let edited = call("edit_comment", json!({ "id": comment, "body": "hello" }))
            .await
            .unwrap();
        assert_eq!(edited["body"], "hello");
        let deleted = call("delete_comment", json!({ "id": comment }))
            .await
            .unwrap();
        assert_eq!(deleted, json!({ "id": comment, "deleted": true }));

        let hits = call("search", json!({ "query": "R-2" })).await.unwrap();
        assert_eq!(hits[0]["key"], "R-2");
        let tasks = call("search_tasks", json!({ "q": "t-3" })).await.unwrap();
        assert_eq!(tasks[0]["key"], "T-3");
        assert_eq!(
            call("get_item", json!({ "key": "T-9" }))
                .await
                .unwrap_err()
                .1,
            "T-9 not found"
        );

        // Writes check the resolved ticket's type, not the prefix.
        let renamed = call("update_task", json!({ "key": "g-3", "name": "Renamed" }))
            .await
            .unwrap();
        assert_eq!(
            (&renamed["key"], &renamed["name"]),
            (&json!("T-3"), &json!("Renamed"))
        );
        let error = call("update_task", json!({ "key": "G-1", "name": "X" })).await;
        assert_eq!(
            error.unwrap_err().1,
            "G-1 is a goal, but update_task needs a task"
        );
        let task = call("create_task", json!({ "name": "P", "parent": "G-1" }))
            .await
            .unwrap(); // T-4
        assert_eq!(task["parent"], json!({ "kind": "goal", "key": "G-1" }));
        let error = call("create_task", json!({ "name": "X", "parent": "R-2" })).await;
        assert_eq!(
            error.unwrap_err().1,
            "R-2 is a routine, but parent needs a goal or task"
        );

        let step = call("add_step", json!({ "task_key": "t-3", "text": "S" }))
            .await
            .unwrap();
        assert_eq!(step["task_key"], "T-3");
        let error = call("add_step", json!({ "task_key": "G-1", "text": "S" })).await;
        assert_eq!(
            error.unwrap_err().1,
            "G-1 is a goal, but add_step needs a task"
        );
        call("create_task", json!({ "name": "Other" }))
            .await
            .unwrap(); // T-5
        let moved = call(
            "update_step",
            json!({ "id": step["id"], "task_key": "T-5" }),
        )
        .await
        .unwrap();
        assert_eq!(moved["task_key"], "T-5");
        let deleted = call("delete_step", json!({ "id": step["id"] }))
            .await
            .unwrap();
        assert_eq!(deleted, json!({ "id": step["id"], "deleted": true }));

        let ticked = call("tick_routine", json!({ "key": "R-2", "value": "success" }))
            .await
            .unwrap();
        assert_eq!(ticked["value"], "success");
        let error = call("tick_routine", json!({ "key": "T-3", "value": "success" })).await;
        assert_eq!(
            error.unwrap_err().1,
            "T-3 is a task, but a tick needs a routine"
        );

        let error = call("delete_item", json!({ "key": "G-1" }))
            .await
            .unwrap_err();
        assert_eq!(
            error.1,
            "G-1 has 2 tasks, 1 routine; move or delete them first"
        );
        let deleted = call("delete_item", json!({ "key": "R-2" })).await.unwrap();
        assert_eq!(deleted, json!({ "key": "R-2", "deleted": true }));
        let error = call("delete_item", json!({ "key": "R-2" })).await;
        assert_eq!(error.unwrap_err().1, "R-2 not found");
    }

    #[tokio::test]
    async fn hierarchy_tools_build_and_change_the_tree() {
        let mcp = mcp().await;
        let call = async |name: &str, args: Value| mcp.call(name, args).await;
        let error = async |name: &str, args: Value| call(name, args).await.unwrap_err().1;
        call("create_goal", json!({ "name": "G" })).await.unwrap(); // G-1
        let parent = call("create_task", json!({ "name": "Spring cleaning" }))
            .await
            .unwrap(); // T-2
        assert_eq!(parent["parent"], Value::Null);
        let child = call(
            "create_child",
            json!({ "parent_key": "t-2", "name": "Wash the windows", "status": "todo" }),
        )
        .await
        .unwrap(); // T-3
        assert_eq!(child["parent"], json!({ "kind": "task", "key": "T-2" }));
        call(
            "create_child",
            json!({ "parent_key": "T-3", "name": "Buckets" }),
        )
        .await
        .unwrap(); // T-4
        call("create_task", json!({ "name": "Loose" }))
            .await
            .unwrap(); // T-5
        call(
            "create_routine",
            json!({ "name": "Air out", "parent": "T-2" }),
        )
        .await
        .unwrap(); // R-6
        call(
            "add_step",
            json!({ "task_key": "T-3", "text": "Rinse", "status": "done" }),
        )
        .await
        .unwrap();
        assert_eq!(
            error("create_child", json!({ "parent_key": "R-6", "name": "X" })).await,
            "R-6 is a routine, but parent needs a goal or task"
        );
        assert_eq!(
            error(
                "create_child",
                json!({ "parent_key": "T-2", "parent": "G-1", "name": "X" })
            )
            .await,
            "Unknown field parent; use parent_key"
        );

        let outline = call("get_outline", json!({ "steps": true })).await.unwrap();
        let step = &call("get_item", json!({ "key": "T-3" })).await.unwrap()["steps"][0]["id"];
        assert_eq!(
            outline,
            json!(
                "G-1 G [backlog]\nNo goal\n  T-2 Spring cleaning [backlog]\n    T-3 Wash the windows [todo]\n      T-4 Buckets [backlog]\n    R-6 Air out (every day) [building]\n  T-5 Loose [backlog]\n"
            )
        );
        let outline = call(
            "get_outline",
            json!({ "steps": true, "include_done": true, "root": "T-3" }),
        )
        .await
        .unwrap();
        assert_eq!(
            outline,
            json!(format!(
                "T-3 Wash the windows [todo]\n  T-4 Buckets [backlog]\n  S {} Rinse [done]\n",
                step.as_str().unwrap()
            ))
        );
        let hierarchy = call("get_hierarchy", json!({ "key": "T-4" }))
            .await
            .unwrap();
        assert_eq!(
            hierarchy,
            json!(
                "T-2 Spring cleaning [backlog]\n  T-3 Wash the windows [todo]\n    T-4 Buckets [backlog]"
            )
        );
        // T-3: its done step plus T-4, empty, as one open unit. T-2 counts T-3's roll-up.
        let item = call("get_item", json!({ "key": "T-2" })).await.unwrap();
        assert_eq!(item["progress"], json!({ "done": 1, "total": 2 }));
        assert_eq!(item["children"][0]["children"][0]["key"], "T-4");
        let goals = call("list_goals", json!({})).await.unwrap();
        assert_eq!(goals["no_goal"].as_array().unwrap().len(), 1);
        assert_eq!(goals["no_goal"][0]["key"], "T-2");
        // T-3 is todo, so its backlog child shows; T-2's own backlog child T-3 isn't in backlog.
        let backlog = call("get_backlog", json!({})).await.unwrap();
        let keys = (backlog["general"].as_array().unwrap().iter())
            .map(|row| row["key"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(keys, ["T-2", "T-4", "T-5"]);

        // attach_child applies the parent rules and refuses cycles, direct and indirect.
        let cycle = "A ticket cannot be its own ancestor";
        for (key, parent) in [
            ("T-2", "T-2"),
            ("T-2", "T-3"),
            ("T-2", "T-4"),
            ("T-3", "T-4"),
        ] {
            let args = json!({ "key": key, "parent_key": parent });
            assert_eq!(
                error("attach_child", args).await,
                cycle,
                "{key} under {parent}"
            );
        }
        assert_eq!(
            error("attach_child", json!({ "key": "G-1", "parent_key": "T-2" })).await,
            "T-2 is a task, but parent needs a goal"
        );
        assert_eq!(
            error("attach_child", json!({ "key": "T-5", "parent_key": "R-6" })).await,
            "R-6 is a routine, but parent needs a goal or task"
        );
        assert_eq!(
            error("attach_child", json!({ "key": "T-5" })).await,
            "parent_key is required"
        );
        let moved = call("attach_child", json!({ "key": "t-2", "parent_key": "G-1" }))
            .await
            .unwrap();
        assert_eq!(moved["parent"], json!({ "kind": "goal", "key": "G-1" }));
        let moved = call("attach_child", json!({ "key": "R-6", "parent_key": "T-5" }))
            .await
            .unwrap();
        assert_eq!(moved["parent"], json!({ "kind": "task", "key": "T-5" }));
        call("create_goal", json!({ "name": "Sub", "parent": "G-1" }))
            .await
            .unwrap(); // G-7
        assert_eq!(
            error("attach_child", json!({ "key": "G-1", "parent_key": "G-7" })).await,
            cycle
        );
        let item = call("get_item", json!({ "key": "T-4" })).await.unwrap();
        assert_eq!(
            (item["breadcrumb"].as_array().unwrap().iter())
                .map(|c| c["key"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["G-1", "T-2", "T-3"]
        );

        // detach_parent makes a ticket top-level; routines always keep a parent.
        let detached = call("detach_parent", json!({ "key": "T-3" }))
            .await
            .unwrap();
        assert_eq!(detached["parent"], Value::Null);
        let detached = call("detach_parent", json!({ "key": "G-7" }))
            .await
            .unwrap();
        assert_eq!(detached["parent"], Value::Null);
        assert_eq!(
            error("detach_parent", json!({ "key": "R-6" })).await,
            "Routines need a parent; use attach_child to move one instead"
        );
        assert_eq!(
            error(
                "detach_parent",
                json!({ "key": "T-3", "parent_key": "G-1" })
            )
            .await,
            "Unknown field parent_key"
        );
        assert_eq!(
            error("delete_item", json!({ "key": "T-3" })).await,
            "T-3 has 1 task; move or delete them first"
        );
    }

    #[test]
    fn routine_days_become_runs_for_mcp() {
        let day = |date: &str, value: &str| json!({ "date": date, "value": value, "ticked_at": "2026-12-01T08:00:00Z" });
        let mut output = json!({
            "today": "2026-12-07",
            "routine": {
                "scheduled_today": true,
                "days": [
                    day("2026-11-30", "success"), day("2026-12-01", "success"), day("2026-12-02", "success"),
                    day("2026-12-03", "fail"),
                    day("2026-12-05", "fail"),
                    day("2026-12-06", "success"), day("2026-12-07", "success"),
                ],
            },
            "rail": [{ "week": [day("2026-12-07", "fail")] }, { "week": [] }],
        });
        compact_days(&mut output);
        assert_eq!(
            output,
            json!({
                "today": "2026-12-07",
                "routine": {
                    "scheduled_today": true,
                    "days": [
                        { "from": "2026-11-30", "to": "2026-12-02", "value": "success" },
                        { "from": "2026-12-03", "to": "2026-12-03", "value": "fail" },
                        { "from": "2026-12-05", "to": "2026-12-05", "value": "fail" },
                        { "from": "2026-12-06", "to": "2026-12-07", "value": "success" },
                    ],
                },
                "rail": [{ "week": [{ "from": "2026-12-07", "to": "2026-12-07", "value": "fail" }] }, { "week": [] }],
            })
        );
    }
}
