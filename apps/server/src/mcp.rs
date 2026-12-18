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
    db::{self, Error, Kind, Result},
    links, pages,
    search::{self, Index},
    writes::{self, argument, entity_schema, object_schema},
};

const INSTRUCTIONS: &str = "The hierarchy is Goal > Project > Task > Step. Projects can nest, projects and tasks can have no parent, and routines belong to a goal or project. Pinning a step puts it in Focus. Pinning a task puts it on the Board and moves it from backlog to todo. New projects and tasks start in backlog status, and the Backlog lists only those still in it. Goals, projects and tasks have keys such as G-1, P-2 or T-3, which people read in the app. Any tool argument that names a goal, project or task also takes its key: key in place of kind and id (or id on update tools), {key} for a parent, root, reordered item or link end, task_key for task_id and parent_key for reorder_children's parent. Put a key in a search query to get that item first. Use search or get_outline first to find where things belong before creating. Goals, projects and tasks can carry spaces (scopes such as homelab or household) that their descendants inherit; pass space to search, get_outline, search_tasks or get_backlog to stay within one, and list_spaces shows those in use.";
const ITEM_KINDS: &[Kind] = &[Kind::Goal, Kind::Project, Kind::Task, Kind::Routine];
const KEYED: &[Kind] = &[Kind::Goal, Kind::Project, Kind::Task];
const PARENTS: &[Kind] = &[Kind::Goal, Kind::Project];
const DELETABLE_KINDS: &[Kind] = &[
    Kind::Goal,
    Kind::Project,
    Kind::Task,
    Kind::Routine,
    Kind::Step,
];
const UPDATES: &[(&str, Kind, &str)] = &[
    (
        "update_goal",
        Kind::Goal,
        "Patch a goal's name, description, color, status or sidebar pin.",
    ),
    (
        "update_project",
        Kind::Project,
        "Patch a project. Use {kind, id} for its parent (null for none) or backlog_list_id to append to a list (null for general).",
    ),
    (
        "update_task",
        Kind::Task,
        "Patch a task, including its Board pin (pinning a backlog task makes it todo), backlog list, parent ({kind, id}) or deadline (YYYY-MM-DD). Null clears optional fields or moves the task to the general backlog for backlog_list_id.",
    ),
    (
        "update_routine",
        Kind::Routine,
        "Patch a routine's schedule, status, pin or parent ({kind, id}). Use YYYY-MM-DD for anchor_date and null to clear time.",
    ),
    (
        "update_step",
        Kind::Step,
        "Patch a step, move it with task_id or pin it to Focus. Use YYYY-MM-DD for due, null to clear it and environment_ids to replace the whole set.",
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
        "create_goal" | "create_project" | "create_task" | "create_routine" | "add_step"
        | "add_steps" | "add_comment" => (false, false, false),
        "add_link" => (false, false, true),
        "update_goal" | "update_project" | "update_task" | "update_routine" | "update_step"
        | "edit_comment" | "tick_routine" | "reorder_children" => (false, false, true),
        "delete_item" | "delete_comment" | "delete_link" => (false, true, true),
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

fn with_id(mut schema: Value, field: &str) -> Value {
    schema["properties"][field] = json!({ "type": "integer" });
    schema["required"]
        .as_array_mut()
        .unwrap()
        .push(json!(field));
    schema
}

/// An item as `kind` and `id`, or as a `key` such as T-3 for a goal, project or task.
fn item_ref_schema(kinds: &[Kind]) -> Value {
    object_schema(
        json!({
            "kind": { "type": "string", "enum": kinds },
            "id": { "type": "integer" },
            "key": { "type": "string", "description": KEY },
        }),
        &[],
    )
}

const KEY: &str = "A goal, project or task key such as T-3 (any case), in place of kind and id. The number alone identifies the item, so a key with another type's prefix still finds it.";

/// `schema` plus an `id_field` and a `key_field`, either of which names the item.
fn with_id_or_key(mut schema: Value, id_field: &str, key_field: &str, what: &str) -> Value {
    schema["properties"][id_field] = json!({ "type": "integer" });
    schema["properties"][key_field] = json!({
        "type": "string",
        "description": format!("The {what}'s key such as T-3 (any case), in place of {id_field}."),
    });
    schema
}

const SPACE_FILTER: &str = "Only items whose effective spaces (their own plus every ancestor's) include this space, case-insensitively.";

fn tools() -> Vec<Tool> {
    let empty = object_schema(json!({}), &[]);
    let space = json!({ "type": "string", "description": SPACE_FILTER });
    let step = entity_schema(Kind::Step, true);
    let mut add_comment = item_ref_schema(ITEM_KINDS);
    add_comment["properties"]["body"] = json!({ "type": "string" });
    add_comment["required"]
        .as_array_mut()
        .unwrap()
        .push(json!("body"));
    let mut tools = vec![
        tool("get_version", "Get the server version.", empty.clone()),
        tool(
            "get_focus",
            "Get today's due steps, routines and pinned steps, optionally filtered by step environment. Compact routines carry today's effective value. Set compact to false for counts, routine week history and upcoming steps. Routine history is {from, to, value} runs of consecutive success or fail days, never in the future; days outside the runs are skipped, except that an unrecorded today is pending when scheduled_today is true.",
            object_schema(
                json!({
                    "env_id": { "type": "integer" },
                    "show_done": { "type": "boolean", "default": false },
                    "compact": { "type": "boolean", "default": true },
                }),
                &[],
            ),
        ),
        tool(
            "get_backlog",
            "List projects and tasks in backlog status, in the general backlog and each named list, in display order.",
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
            "List environment IDs and names for tagging steps or filtering Focus.",
            empty.clone(),
        ),
        tool(
            "list_spaces",
            "List spaces in use, most used first. count is the goals, projects and tasks that set the space themselves; inherited_count is those that only inherit it from an ancestor.",
            empty,
        ),
        tool(
            "get_item",
            "Get a goal, project, task or routine by kind and id, or a goal, project or task by key (such as T-3), with its details, including key, spaces (its own) and effective_spaces (its own plus every ancestor's), and its details such as goal or project children (in their manual order), task steps or routine history. Goals, projects and tasks list their links as {id, type, label, item}, where type and label read from this item's side (blocked_by: \"is blocked by\" item). A routine's days are the last five weeks as {from, to, value} runs of consecutive success or fail days, never in the future. Days outside the runs are skipped, except that an unrecorded today is pending when scheduled_today is true.",
            item_ref_schema(ITEM_KINDS),
        ),
        tool(
            "search_tasks",
            "Search only open tasks by name. An empty query returns up to 20 open tasks, most recently updated first.",
            object_schema(json!({ "q": { "type": "string" }, "space": space }), &["q"]),
        ),
        tool(
            "search",
            "Semantic search by meaning (EmbeddingGemma, multilingual) over goals, projects, tasks, routines, steps and comments. Returns only relevant matches; an empty result means nothing related exists. A key such as T-3 in the query returns that goal, project or task first, with exact: true and score 1, whatever the other filters; this works even while semantic search is disabled or warming up. Use get_outline to browse instead. Hits are ranked by cosine score and carry kind, id, key (goals, projects and tasks), name (text for steps and comments), status, path ({kind, id, name} from the root goal, or the root project when there is no goal, down to the direct parent), spaces (effective: the hit's own plus every ancestor's) and score; comments also carry their parent item. Done, cancelled and accomplished items, done or skipped steps, and anything under them are left out unless include_done is true. Returns an error while the index warms up, or when the server has not accepted the Gemma terms.",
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
            "Get the whole hierarchy, or the subtree under root, as compact indented text with children in their manual order. Lines are indented two spaces per level. Goals, projects and tasks read <key> <name> [status] (id <id>), such as T-19 Register for telc [todo] (id 42); routines read R<id> <name> (<schedule>) [status] and steps S<id> <text> [status]. Projects (with their subtrees) and then tasks without a parent are listed under \"No goal\". steps adds steps under tasks. Done, cancelled and accomplished items and done or skipped steps are hidden with their subtrees unless include_done is true. space keeps only subtrees in that space: an item that sets it keeps its whole subtree, and its ancestors outside the space stay as context lines ending in \"(outside space)\".",
            object_schema(
                json!({
                    "include_done": { "type": "boolean", "default": false },
                    "steps": { "type": "boolean", "default": false },
                    "root": item_ref_schema(ITEM_KINDS),
                    "space": space,
                }),
                &[],
            ),
        ),
        tool(
            "get_hierarchy",
            "Get the parent chain of an item found via search, get_focus or get_item, as text in get_outline's notation: one line per ancestor from the root down to the item itself. For a comment the chain ends with its item, then a line C<id> comment: <start of the body>.",
            item_ref_schema(search::KINDS),
        ),
        tool(
            "create_goal",
            "Create a goal with an optional color, status and sidebar pin.",
            entity_schema(Kind::Goal, true),
        ),
        tool(
            "create_project",
            "Create a project under a goal or another project specified by parent {kind, id}, or with parent null or omitted for a project without a goal. Status defaults to backlog. An optional backlog_list_id drops it into a backlog list.",
            entity_schema(Kind::Project, true),
        ),
        tool(
            "create_task",
            "Create a task with an optional deadline (YYYY-MM-DD) and backlog list. Status defaults to backlog, or todo when pinned. Set parent to {kind, id} or null for a standalone task.",
            entity_schema(Kind::Task, true),
        ),
        tool(
            "create_routine",
            "Create a routine under a goal or project specified by parent {kind, id}. An optional schedule uses ISO weekdays and a YYYY-MM-DD anchor date.",
            entity_schema(Kind::Routine, true),
        ),
        tool(
            "add_step",
            "Append one step to a task. Set due in YYYY-MM-DD or null, and use environment_ids to assign its environment set.",
            with_id_or_key(step.clone(), "task_id", "task_key", "task"),
        ),
        tool(
            "add_steps",
            "Append steps to a task in array order as one transaction. Each step takes the same fields as add_step except task_id, which is supplied once for the batch.",
            with_id_or_key(
                object_schema(
                    json!({ "steps": { "type": "array", "items": step } }),
                    &["steps"],
                ),
                "task_id",
                "task_key",
                "task",
            ),
        ),
        tool(
            "list_comments",
            "List Markdown comments on a goal, project, task or routine, newest first.",
            item_ref_schema(ITEM_KINDS),
        ),
        tool(
            "add_comment",
            "Add a Markdown comment to a goal, project, task or routine.",
            add_comment,
        ),
        tool(
            "edit_comment",
            "Replace a comment's Markdown body by comment ID.",
            with_id(entity_schema(Kind::Comment, false), "id"),
        ),
        tool(
            "delete_comment",
            "Delete a single comment by ID and return the number of comments deleted.",
            object_schema(json!({ "id": { "type": "integer" } }), &["id"]),
        ),
        tool(
            "tick_routine",
            "Set a routine tick to success or fail, or use skip to delete the record. The YYYY-MM-DD date defaults to today. Returns {date, value, streak}: the effective value for that date and the updated streak.",
            object_schema(
                json!({
                    "routine_id": { "type": "integer" },
                    "date": { "type": "string", "format": "date" },
                    "value": { "type": "string", "enum": writes::TICK_VALUES },
                }),
                &["routine_id", "value"],
            ),
        ),
        tool(
            "reorder_children",
            "Set the manual order of a goal's or project's direct children. Name the parent by parent_kind and parent_id, or by parent_key. List every child project, task and routine of the parent exactly once, in the new order, each as {kind, id} or {key}.",
            object_schema(
                json!({
                    "parent_kind": { "type": "string", "enum": PARENTS },
                    "parent_id": { "type": "integer" },
                    "parent_key": { "type": "string", "description": "The goal's or project's key such as P-2, in place of parent_kind and parent_id." },
                    "items": { "type": "array", "items": item_ref_schema(&[Kind::Project, Kind::Task, Kind::Routine]) },
                }),
                &["items"],
            ),
        ),
        tool(
            "add_link",
            &format!(
                "Link two goals, projects or tasks, in any combination, and return the link as from reads it: {{id, type, label, item}}. type reads from the from side: {}. An inverse type is stored as its counterpart the other way round, so either side shows the link. Linking the same pair again returns the existing link. get_item lists an item's links.",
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
                json!({
                    "type": { "type": "string", "enum": links::names() },
                    "from": item_ref_schema(links::KINDS),
                    "to": item_ref_schema(links::KINDS),
                }),
                &["type", "from", "to"],
            ),
        ),
        tool(
            "delete_link",
            "Delete a link by the id that get_item or add_link returns. Deleting a goal, project or task deletes its links.",
            object_schema(json!({ "id": { "type": "integer" } }), &["id"]),
        ),
        tool(
            "delete_item",
            "Permanently delete an item and return counts of deleted rows by table. Goals and projects can only be deleted once their child projects, tasks and routines have been moved or deleted. Their comments are deleted with them. Deleting a task also deletes its steps, their environment assignments, and its comments. Deleting a routine also deletes its ticks and comments. Deleting a step also deletes its environment assignments. Deleting a goal, project or task also deletes its links.",
            item_ref_schema(DELETABLE_KINDS),
        ),
    ];
    tools.extend(UPDATES.iter().map(|&(name, kind, description)| {
        let mut schema = entity_schema(kind, false);
        schema = match kind {
            Kind::Goal | Kind::Project | Kind::Task => {
                with_id_or_key(schema, "id", "key", kind.name())
            }
            Kind::Step => with_id(with_id_or_key(schema, "task_id", "task_key", "task"), "id"),
            _ => with_id(schema, "id"),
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

/// The item named by `kind` and `id`; `Mcp::expand_keys` has already turned a `key` into them.
fn item_ref(args: &Value, tool: &str, allowed: &[Kind]) -> Result<db::ParentRef> {
    if args["kind"].is_null() {
        return Err(Error::invalid("Pass key (such as T-3), or kind and id"));
    }
    Ok(db::ParentRef {
        kind: kind(args, tool, allowed)?,
        id: argument(args, "id", "an integer")?,
    })
}

/// The id in `field`, or a clear error naming `key_field`, its key alternative.
fn id_or_key(args: &Value, field: &str, key_field: &str) -> Result<i64> {
    if args[field].is_null() {
        return Err(Error::invalid(format!(
            "Pass {key_field} (such as T-3), or {field}"
        )));
    }
    argument(args, field, "an integer")
}

fn kind(args: &Value, tool: &str, allowed: &[Kind]) -> Result<Kind> {
    Kind::parse(
        &argument::<String>(args, "kind", "a string")?,
        &format!(" for {tool}"),
        allowed,
    )
}

impl Mcp {
    /// The goal, project or task `key` names, if its type (not its prefix) is one of `allowed`.
    async fn resolve(&self, key: Value, what: &str, allowed: &[Kind]) -> Result<db::ParentRef> {
        let key: String =
            serde_json::from_value(key).map_err(|_| Error::expected(what, "a key such as T-3"))?;
        let item = db::find_key(&mut *self.0.acquire().await?, &key).await?;
        if !allowed.contains(&item.kind) {
            let names = allowed.iter().map(|kind| kind.name()).collect::<Vec<_>>();
            return Err(Error::invalid(format!(
                "{} is a {}, but {what} needs a {}",
                key.trim().to_uppercase(),
                item.kind.name(),
                names.join(" or ")
            )));
        }
        Ok(item)
    }

    /// Rewrites every key argument into the id form the tool takes, so all tools resolve keys
    /// alike: `key` (into `id` for update tools, else `kind` and `id`), `task_key` into
    /// `task_id`, `parent_key` into `parent_kind` and `parent_id`, and `{key}` objects in
    /// `parent`, `root`, `items`, `from` and `to` into `{kind, id}`.
    async fn expand_keys(&self, tool: &str, args: &mut Value) -> Result<()> {
        let Some(args) = args.as_object_mut() else {
            return Ok(());
        };
        if let Some(key) = args.remove("key") {
            let update = UPDATES.iter().find(|(name, ..)| *name == tool);
            let allowed = update.map_or(KEYED, |(_, kind, _)| std::slice::from_ref(kind));
            let item = self.resolve(key, tool, allowed).await?;
            args.insert("id".into(), json!(item.id));
            if update.is_none() {
                args.insert("kind".into(), json!(item.kind));
            }
        }
        if let Some(key) = args.remove("task_key") {
            let task = self.resolve(key, tool, &[Kind::Task]).await?;
            args.insert("task_id".into(), json!(task.id));
        }
        if let Some(key) = args.remove("parent_key") {
            let parent = self.resolve(key, "parent_key", PARENTS).await?;
            args.insert("parent_kind".into(), json!(parent.kind));
            args.insert("parent_id".into(), json!(parent.id));
        }
        for (field, allowed) in [
            ("parent", PARENTS),
            ("root", KEYED),
            ("from", links::KINDS),
            ("to", links::KINDS),
            ("items", &[Kind::Project, Kind::Task][..]),
        ] {
            let refs = match args.get_mut(field) {
                Some(Value::Array(items)) => items.iter_mut().collect(),
                Some(item) => vec![item],
                None => Vec::new(),
            };
            for item in refs {
                if let Some(key) = item.as_object_mut().and_then(|item| item.remove("key")) {
                    let found = self.resolve(key, field, allowed).await?;
                    item["kind"] = json!(found.kind);
                    item["id"] = json!(found.id);
                }
            }
        }
        Ok(())
    }

    async fn call(&self, name: &str, mut args: Value) -> Result<Value> {
        let pool = &self.0;
        self.expand_keys(name, &mut args).await?;
        if let Some(&(_, kind, _)) = UPDATES.iter().find(|&&(tool, _, _)| tool == name) {
            let id = if matches!(kind, Kind::Goal | Kind::Project | Kind::Task) {
                id_or_key(&args, "id", "key")?
            } else {
                argument(&args, "id", "an integer")?
            };
            args.as_object_mut().unwrap().remove("id");
            return writes::update(pool, kind, id, args).await;
        }
        let id = || argument(&args, "id", "an integer");
        let task_id = || id_or_key(&args, "task_id", "task_key");
        match name {
            "get_version" => Ok(json!({ "version": crate::VERSION })),
            "get_focus" => {
                pages::focus(
                    pool,
                    optional(&args, "env_id", "an integer")?,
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
                let item = item_ref(&args, name, ITEM_KINDS)?;
                pages::detail(pool, item.kind, item.id).await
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
                let root = match optional::<Value>(&args, "root", "an object")? {
                    Some(root) => Some(item_ref(&root, name, ITEM_KINDS)?),
                    None => None,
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
                let item = item_ref(&args, name, search::KINDS)?;
                (search::hierarchy(pool, item.kind, item.id).await).map(Value::String)
            }
            "create_goal" => writes::create(pool, Kind::Goal, args).await,
            "create_project" => writes::create(pool, Kind::Project, args).await,
            "create_task" => writes::create(pool, Kind::Task, args).await,
            "create_routine" => writes::create(pool, Kind::Routine, args).await,
            "add_step" => {
                let task_id = task_id()?;
                args.as_object_mut().unwrap().remove("task_id");
                writes::add_step(pool, task_id, args).await
            }
            "add_steps" => {
                let task_id = task_id()?;
                let steps = argument(&args, "steps", "an array of step objects")?;
                Ok(json!(writes::add_steps(pool, task_id, steps).await?))
            }
            "list_comments" => {
                let item = item_ref(&args, name, ITEM_KINDS)?;
                Ok(json!(db::comments(pool, item.kind, item.id).await?))
            }
            "add_comment" => {
                let item = item_ref(&args, name, ITEM_KINDS)?;
                let body = json!({ "body": args["body"] });
                writes::add_comment(pool, item.kind, item.id, body).await
            }
            "edit_comment" => {
                writes::update(pool, Kind::Comment, id()?, json!({ "body": args["body"] })).await
            }
            "delete_item" | "delete_comment" => {
                let (kind, id) = if name == "delete_comment" {
                    (Kind::Comment, id()?)
                } else {
                    let item = item_ref(&args, name, DELETABLE_KINDS)?;
                    (item.kind, item.id)
                };
                let deleted = writes::delete(pool, kind, id).await?;
                Ok(json!({ "kind": kind, "id": id, "deleted": deleted }))
            }
            "add_link" => links::create(pool, args).await,
            "delete_link" => {
                links::delete(pool, id()?).await?;
                Ok(json!({ "id": id()?, "deleted": true }))
            }
            "reorder_children" => {
                if args["parent_kind"].is_null() {
                    return Err(Error::invalid(
                        "Pass parent_key (such as P-2), or parent_kind and parent_id",
                    ));
                }
                let parent = db::ParentRef {
                    kind: Kind::parse(
                        &argument::<String>(&args, "parent_kind", "a string")?,
                        &format!(" for {name}"),
                        PARENTS,
                    )?,
                    id: argument(&args, "parent_id", "an integer")?,
                };
                writes::reorder_children(pool, parent, &args).await?;
                pages::detail(pool, parent.kind, parent.id)
                    .await
                    .map(|detail| {
                        json!({ "children": detail["children"].as_array().unwrap().iter()
                        .map(|c| {
                            let mut child = json!({ "kind": c["kind"], "id": c["id"], "name": c["name"] });
                            if !c["key"].is_null() {
                                child["key"] = c["key"].clone();
                            }
                            child
                        })
                        .collect::<Vec<_>>() })
                    })
            }
            "tick_routine" => {
                let day = optional::<String>(&args, "date", "a string")?
                    .map(|value| writes::date("date", &value))
                    .transpose()?;
                let value: String = argument(&args, "value", "a string")?;
                let id = argument(&args, "routine_id", "an integer")?;
                let result = writes::tick(pool, id, day, &value).await?;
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
            "create_project",
            "create_task",
            "create_routine",
            "add_step",
            "add_steps",
            "add_comment",
        ];
        let modifying = [
            "update_goal",
            "update_project",
            "update_task",
            "update_routine",
            "update_step",
            "edit_comment",
            "tick_routine",
            "reorder_children",
            "add_link",
        ];
        let destructive = ["delete_item", "delete_comment", "delete_link"];
        assert_eq!(tools.len(), 32);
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

    #[tokio::test]
    async fn links_take_keys_and_show_on_get_item() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        crate::db::migrate(&pool).await.unwrap();
        let mcp = Mcp(pool, Default::default());
        let call = async |name: &str, args: Value| mcp.call(name, args).await;
        call("create_goal", json!({ "name": "Goal" }))
            .await
            .unwrap(); // G-1
        let task = call("create_task", json!({ "name": "Task" }))
            .await
            .unwrap(); // T-2

        let link = call(
            "add_link",
            json!({ "type": "blocked_by", "from": { "key": "g-1" }, "to": { "kind": "task", "id": task["id"] } }),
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

        let routine = call(
            "add_link",
            json!({ "type": "blocks", "from": { "key": "T-2" }, "to": { "kind": "routine", "id": 1 } }),
        )
        .await;
        assert!(routine.unwrap_err().1.contains("Invalid kind 'routine'"));
        let missing = call(
            "add_link",
            json!({ "type": "blocks", "from": { "key": "T-2" }, "to": { "key": "T-9" } }),
        )
        .await;
        assert_eq!(missing.unwrap_err().1, "item T-9 not found");

        call("delete_link", json!({ "id": link["id"] }))
            .await
            .unwrap();
        let item = call("get_item", json!({ "key": "G-1" })).await.unwrap();
        assert_eq!(item["links"], json!([]));
    }

    #[tokio::test]
    async fn get_version_returns_server_version() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .connect_lazy("sqlite::memory:")
            .unwrap();
        let result = Mcp(pool, Default::default())
            .call("get_version", json!({}))
            .await
            .unwrap();
        assert_eq!(result, json!({ "version": crate::VERSION }));
    }

    #[tokio::test]
    async fn environment_and_focus_outputs() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        crate::db::migrate(&pool).await.unwrap();
        let focus = pages::focus(&pool, None, false, false).await.unwrap();
        let mcp = Mcp(pool, Default::default());
        let environments = mcp.call("list_environments", json!({})).await.unwrap();
        assert_eq!(
            environments,
            json!([
                { "id": 1, "name": "Home" },
                { "id": 2, "name": "Computer" },
                { "id": 3, "name": "Phone" },
                { "id": 4, "name": "Town" }
            ])
        );
        assert_eq!(
            mcp.call("get_focus", json!({ "compact": false }))
                .await
                .unwrap(),
            focus
        );
        let old_field = ["emo", "ji"].concat();
        for output in [focus, environments] {
            for field in [old_field.as_str(), "icon", "color"] {
                assert!(!output.to_string().contains(&format!("\"{field}\":")));
            }
        }
    }

    #[test]
    fn labels_are_offered_on_goal_project_and_task_tools_only() {
        for tool in tools() {
            let properties = tool.input_schema["properties"].as_object().unwrap();
            let has_labels = properties.contains_key("labels");
            assert_eq!(
                properties.contains_key("spaces"),
                has_labels,
                "{}",
                tool.name
            );
            let expected = [
                "create_goal",
                "create_project",
                "create_task",
                "update_goal",
                "update_project",
                "update_task",
            ]
            .contains(&tool.name.as_ref());
            assert_eq!(has_labels, expected, "{}", tool.name);
        }
    }

    #[tokio::test]
    async fn labels_round_trip_through_tools() {
        use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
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
        let mcp = Mcp(pool.clone(), Default::default());
        let call = async |name: &str, args: Value| mcp.call(name, args).await;

        let task = call(
            "create_task",
            json!({ "name": "Task", "labels": ["  Deep  work ", "deep-WORK", "Health"] }),
        )
        .await
        .unwrap();
        assert_eq!(task["labels"], json!(["Deep-work", "Health"]));

        let goal = call(
            "create_goal",
            json!({ "name": "Goal", "labels": ["health"] }),
        )
        .await
        .unwrap();
        assert_eq!(goal["labels"], json!(["Health"]), "first-seen casing wins");
        let goal_id = goal["id"].as_i64().unwrap();
        let project = call(
            "create_project",
            json!({ "name": "Project", "parent": { "kind": "goal", "id": goal_id }, "labels": ["paperwork"] }),
        )
        .await
        .unwrap();
        let project_id = project["id"].as_i64().unwrap();

        let detail = call("get_item", json!({ "kind": "goal", "id": goal_id }))
            .await
            .unwrap();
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

        let suggestions = pages::search_labels(&pool, "", None).await.unwrap();
        assert_eq!(
            suggestions,
            json!([
                { "name": "Health", "count": 2 },
                { "name": "Deep-work", "count": 1 },
                { "name": "paperwork", "count": 1 },
            ])
        );
        let suggestions = pages::search_labels(&pool, "WORK", None).await.unwrap();
        assert_eq!(suggestions[0]["name"], "Deep-work");

        let task_id = task["id"].as_i64().unwrap();
        let task = call("update_task", json!({ "id": task_id, "labels": [] }))
            .await
            .unwrap();
        assert_eq!(task["labels"], json!([]));
        let labels: Vec<String> = sqlx::query_scalar("SELECT name FROM labels ORDER BY name")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(labels, ["Health", "paperwork"], "unused labels are dropped");

        let deleted = call(
            "delete_item",
            json!({ "kind": "project", "id": project_id }),
        )
        .await
        .unwrap();
        assert_eq!(
            deleted["deleted"],
            json!({ "projects": 1, "item_labels": 1 })
        );
        assert_eq!(
            pages::search_labels(&pool, "pap", None).await.unwrap(),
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
            let error = call("update_goal", json!({ "id": goal_id, "labels": labels }))
                .await
                .unwrap_err();
            assert_eq!(error.1, message);
        }
        let error = call(
            "create_routine",
            json!({ "name": "R", "parent": { "kind": "goal", "id": goal_id }, "labels": [] }),
        )
        .await
        .unwrap_err();
        assert_eq!(error.1, "Unknown field labels");
    }

    #[tokio::test]
    async fn spaces_round_trip_and_filter_through_tools() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        crate::db::migrate(&pool).await.unwrap();
        let mcp = Mcp(pool.clone(), Default::default());
        let call = async |name: &str, args: Value| mcp.call(name, args).await;
        let id = |value: &Value| value["id"].as_i64().unwrap();

        let goal = call(
            "create_goal",
            json!({ "name": "Homelab", "spaces": [" Home  lab "] }),
        )
        .await
        .unwrap();
        assert_eq!(goal["spaces"], json!(["Home-lab"]));
        let parent = json!({ "kind": "goal", "id": id(&goal) });
        let project = call(
            "create_project",
            json!({ "name": "Proxy", "parent": parent }),
        )
        .await
        .unwrap();
        let p = json!({ "kind": "project", "id": id(&project) });
        let task = call(
            "create_task",
            json!({ "name": "Launcher icons", "parent": p, "spaces": ["android", "HOME-LAB"] }),
        )
        .await
        .unwrap();
        assert_eq!(
            task["spaces"],
            json!(["android", "Home-lab"]),
            "first casing wins"
        );
        let loose = call(
            "create_task",
            json!({ "name": "Mop", "spaces": ["household"] }),
        )
        .await
        .unwrap();

        let item = call("get_item", json!({ "kind": "task", "id": id(&task) }))
            .await
            .unwrap();
        assert_eq!(item["effective_spaces"], json!(["android", "Home-lab"]));
        let item = call("get_item", json!({ "kind": "project", "id": id(&project) }))
            .await
            .unwrap();
        assert_eq!(item["spaces"], json!([]));
        assert_eq!(item["effective_spaces"], json!(["Home-lab"]));
        assert_eq!(item["inherited_spaces"][0]["from"]["name"], "Homelab");

        assert_eq!(
            call("list_spaces", json!({})).await.unwrap(),
            json!([
                { "name": "Home-lab", "count": 2, "inherited_count": 1 },
                { "name": "android", "count": 1, "inherited_count": 0 },
                { "name": "household", "count": 1, "inherited_count": 0 },
            ])
        );
        assert_eq!(
            pages::search_spaces(&pool, "HO", None).await.unwrap(),
            json!([{ "name": "Home-lab", "count": 2 }, { "name": "household", "count": 1 }])
        );

        let names = |value: Value| {
            value
                .as_array()
                .unwrap()
                .iter()
                .map(|t| t["name"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        let tasks = call("search_tasks", json!({ "q": "", "space": "home lab" }))
            .await
            .unwrap();
        assert_eq!(names(tasks), ["Launcher icons"]);
        let tasks = call("search_tasks", json!({ "q": "", "space": "Household" }))
            .await
            .unwrap();
        assert_eq!(names(tasks), ["Mop"]);
        let backlog = call("get_backlog", json!({ "space": "home-lab" }))
            .await
            .unwrap();
        assert_eq!(
            names(backlog["general"].clone()),
            ["Proxy", "Launcher icons"]
        );
        assert_eq!(
            backlog["general"][1]["effective_spaces"],
            json!(["android", "Home-lab"])
        );
        let backlog = call("get_backlog", json!({})).await.unwrap();
        assert_eq!(backlog["general"].as_array().unwrap().len(), 3);

        call("update_task", json!({ "id": id(&loose), "spaces": [] }))
            .await
            .unwrap();
        let spaces: Vec<String> = sqlx::query_scalar("SELECT name FROM spaces ORDER BY name")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(spaces, ["android", "Home-lab"], "unused spaces are dropped");
        let deleted = call("delete_item", json!({ "kind": "task", "id": id(&task) }))
            .await
            .unwrap();
        assert_eq!(deleted["deleted"], json!({ "tasks": 1, "item_spaces": 2 }));
        let error = call("update_goal", json!({ "id": id(&goal), "spaces": [""] }))
            .await
            .unwrap_err();
        assert_eq!(error.1, "spaces must not be empty");
        let error = call("update_goal", json!({ "id": id(&goal), "spaces": "x" }))
            .await
            .unwrap_err();
        assert_eq!(error.1, "spaces must be an array of strings");
    }

    #[tokio::test]
    async fn reorder_children_sets_a_shared_order() {
        use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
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
        let mcp = Mcp(pool, Default::default());
        let call = async |name: &str, args: Value| mcp.call(name, args).await;
        let id = |value: Value| value["id"].as_i64().unwrap();
        let goal = id(call("create_goal", json!({ "name": "G" })).await.unwrap());
        let parent = json!({ "kind": "goal", "id": goal });
        let project = id(
            call("create_project", json!({ "name": "P", "parent": parent }))
                .await
                .unwrap(),
        );
        let task = id(
            call("create_task", json!({ "name": "T", "parent": parent }))
                .await
                .unwrap(),
        );
        let routine = id(
            call("create_routine", json!({ "name": "R", "parent": parent }))
                .await
                .unwrap(),
        );
        let names = async || {
            call("get_item", json!({ "kind": "goal", "id": goal }))
                .await
                .unwrap()["children"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c["name"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(names().await, ["P", "T", "R"], "new items go at the end");

        let items = json!([
            { "kind": "routine", "id": routine }, { "kind": "task", "id": task }, { "kind": "project", "id": project },
        ]);
        let args = json!({ "parent_kind": "goal", "parent_id": goal, "items": items });
        let result = call("reorder_children", args.clone()).await.unwrap();
        assert_eq!(
            result["children"][0],
            json!({ "kind": "routine", "id": routine, "name": "R" })
        );
        call("reorder_children", args).await.unwrap();
        assert_eq!(names().await, ["R", "T", "P"]);

        let later = id(
            call("create_task", json!({ "name": "Later", "parent": parent }))
                .await
                .unwrap(),
        );
        assert_eq!(names().await, ["R", "T", "P", "Later"]);

        // Moving a task into the project appends it there and drops it from the goal.
        let sub = id(call(
            "create_task",
            json!({ "name": "Sub", "parent": { "kind": "project", "id": project } }),
        )
        .await
        .unwrap());
        call(
            "update_task",
            json!({ "id": later, "parent": { "kind": "project", "id": project } }),
        )
        .await
        .unwrap();
        let children = call("get_item", json!({ "kind": "project", "id": project }))
            .await
            .unwrap()["children"]
            .clone();
        assert_eq!(
            children
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c["id"].as_i64().unwrap())
                .collect::<Vec<_>>(),
            [sub, later]
        );

        for (items, message) in [
            (
                json!([{ "kind": "task", "id": task }]),
                "items must contain every child of the goal exactly once",
            ),
            (
                json!([
                    { "kind": "routine", "id": routine }, { "kind": "task", "id": task }, { "kind": "task", "id": task },
                ]),
                "items must contain every child of the goal exactly once",
            ),
            (
                json!([
                    { "kind": "routine", "id": routine }, { "kind": "task", "id": task }, { "kind": "task", "id": project },
                ]),
                "items must contain every child of the goal exactly once",
            ),
            (
                json!([{ "kind": "goal", "id": goal }]),
                "Invalid kind 'goal' for child; allowed: project, task, routine",
            ),
            (
                json!("nope"),
                "items must be an array of {kind, id} objects",
            ),
        ] {
            let error = call(
                "reorder_children",
                json!({ "parent_kind": "goal", "parent_id": goal, "items": items }),
            )
            .await
            .unwrap_err();
            assert_eq!(error.1, message);
        }
        let error = call(
            "reorder_children",
            json!({ "parent_kind": "task", "parent_id": task, "items": [] }),
        )
        .await
        .unwrap_err();
        assert_eq!(
            error.1,
            "Invalid kind 'task' for reorder_children; allowed: goal, project"
        );
    }

    #[tokio::test]
    async fn projects_can_exist_without_a_goal() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        crate::db::migrate(&pool).await.unwrap();
        let mcp = Mcp(pool, Default::default());
        let call = async |name: &str, args: Value| mcp.call(name, args).await;
        let id = |value: &Value| value["id"].as_i64().unwrap();
        let goal = call("create_goal", json!({ "name": "G" })).await.unwrap();
        let project = call("create_project", json!({ "name": "Spring cleaning" }))
            .await
            .unwrap();
        assert_eq!(project["parent"], Value::Null);
        let p = id(&project);
        let task = call(
            "create_task",
            json!({ "name": "Wash the windows", "parent": { "kind": "project", "id": p } }),
        )
        .await
        .unwrap();
        let t = id(&task);
        call("create_task", json!({ "name": "Loose" }))
            .await
            .unwrap();
        let (g, l) = (id(&goal), t + 1);
        let outline = call("get_outline", json!({})).await.unwrap();
        assert_eq!(
            outline,
            json!(format!(
                "G-1 G [backlog] (id {g})\nNo goal\n  P-2 Spring cleaning [backlog] (id {p})\n    T-3 Wash the windows [backlog] (id {t})\n  T-4 Loose [backlog] (id {l})\n"
            ))
        );
        let hierarchy = call("get_hierarchy", json!({ "kind": "task", "id": t }))
            .await
            .unwrap();
        assert_eq!(
            hierarchy,
            json!(format!(
                "P-2 Spring cleaning [backlog] (id {p})\n  T-3 Wash the windows [backlog] (id {t})"
            ))
        );

        // Into a goal and back out again.
        let moved = call(
            "update_project",
            json!({ "id": p, "parent": { "kind": "goal", "id": g } }),
        )
        .await
        .unwrap();
        assert_eq!(moved["parent"], json!({ "kind": "goal", "id": g }));
        let moved = call("update_project", json!({ "id": p, "parent": null }))
            .await
            .unwrap();
        assert_eq!(moved["parent"], Value::Null);
        let item = call("get_item", json!({ "kind": "project", "id": p }))
            .await
            .unwrap();
        assert_eq!(item["breadcrumb"], json!([]));
        assert_eq!(item["progress"], json!({ "done": 0, "total": 1 }));
        let goals = call("list_goals", json!({})).await.unwrap();
        assert_eq!(goals["no_goal"][0]["name"], "Spring cleaning");
        let error = call(
            "update_project",
            json!({ "id": p, "parent": { "kind": "project", "id": p } }),
        )
        .await
        .unwrap_err();
        assert_eq!(error.1, "A project cannot be its own ancestor");
        let error = call("delete_item", json!({ "kind": "project", "id": p }))
            .await
            .unwrap_err();
        assert_eq!(error.1, "project 1 has 1 task; move or delete them first");
    }

    #[tokio::test]
    async fn keys_name_items_in_tools() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        crate::db::migrate(&pool).await.unwrap();
        let mcp = Mcp(pool, Default::default());
        let call = async |name: &str, args: Value| mcp.call(name, args).await;
        let goal = call("create_goal", json!({ "name": "G" })).await.unwrap();
        assert_eq!(goal["key"], "G-1");
        let parent = json!({ "kind": "goal", "id": goal["id"] });
        call("create_routine", json!({ "name": "R", "parent": parent }))
            .await
            .unwrap();
        let task = call("create_task", json!({ "name": "T", "parent": parent }))
            .await
            .unwrap();
        assert_eq!(task["key"], "T-2", "routines take no number");

        let item = call("get_item", json!({ "key": "t-2" })).await.unwrap();
        assert_eq!((&item["id"], &item["key"]), (&task["id"], &json!("T-2")));
        assert_eq!(item["breadcrumb"][0]["key"], "G-1");
        let goal = call("get_item", json!({ "key": "G-1" })).await.unwrap();
        assert_eq!(goal["children"][1]["key"], "T-2");
        assert!(goal["children"][0].get("key").is_none());
        call("add_comment", json!({ "key": "T-2", "body": "hi" }))
            .await
            .unwrap();
        let comments = call("list_comments", json!({ "key": "T-2" }))
            .await
            .unwrap();
        assert_eq!(comments[0]["body"], "hi");
        let hierarchy = call("get_hierarchy", json!({ "key": "T-2" }))
            .await
            .unwrap();
        assert_eq!(
            hierarchy,
            json!(format!(
                "G-1 G [backlog] (id 1)\n  T-2 T [backlog] (id {})",
                task["id"]
            ))
        );

        // search finds the key with semantic search disabled, as does the CLI through the same tool.
        let hits = call("search", json!({ "query": "T-2" })).await.unwrap();
        assert_eq!(hits[0]["key"], "T-2");
        let tasks = call("search_tasks", json!({ "q": "t-2" })).await.unwrap();
        assert_eq!(tasks[0]["key"], "T-2");
        assert_eq!(
            call("get_item", json!({ "key": "T-9" }))
                .await
                .unwrap_err()
                .1,
            "item T-9 not found"
        );
        assert_eq!(
            call("get_item", json!({})).await.unwrap_err().1,
            "Pass key (such as T-3), or kind and id"
        );

        // Writes take keys too, checked against the resolved item's type, not the prefix.
        let renamed = call("update_task", json!({ "key": "g-2", "name": "Renamed" }))
            .await
            .unwrap();
        assert_eq!(
            (&renamed["key"], &renamed["name"]),
            (&json!("T-2"), &json!("Renamed"))
        );
        let error = call("update_task", json!({ "key": "G-1", "name": "X" })).await;
        assert_eq!(
            error.unwrap_err().1,
            "G-1 is a goal, but update_task needs a task"
        );
        let error = call("update_goal", json!({ "name": "X" })).await;
        assert_eq!(error.unwrap_err().1, "Pass key (such as T-3), or id");
        let project = call(
            "create_project",
            json!({ "name": "P", "parent": { "key": "G-1" } }),
        )
        .await
        .unwrap();
        assert_eq!(project["key"], "P-3");
        assert_eq!(project["parent"], json!({ "kind": "goal", "id": 1 }));
        let error = call(
            "create_task",
            json!({ "name": "X", "parent": { "key": "T-2" } }),
        )
        .await;
        assert_eq!(
            error.unwrap_err().1,
            "T-2 is a task, but parent needs a goal or project"
        );
        let moved = call(
            "update_task",
            json!({ "key": "T-2", "parent": { "key": "P-3" } }),
        )
        .await
        .unwrap();
        assert_eq!(
            moved["parent"],
            json!({ "kind": "project", "id": project["id"] })
        );
        let step = call("add_step", json!({ "task_key": "t-2", "text": "S" }))
            .await
            .unwrap();
        assert_eq!(step["task_id"], task["id"]);
        let error = call("add_steps", json!({ "steps": [] })).await;
        assert_eq!(
            error.unwrap_err().1,
            "Pass task_key (such as T-3), or task_id"
        );
        let error = call("add_step", json!({ "task_key": "P-3", "text": "S" })).await;
        assert_eq!(
            error.unwrap_err().1,
            "P-3 is a project, but add_step needs a task"
        );
        let order = call(
            "reorder_children",
            json!({ "parent_key": "G-1", "items": [{ "key": "P-3" }, { "kind": "routine", "id": 1 }] }),
        )
        .await
        .unwrap();
        assert_eq!(order["children"][0]["key"], "P-3");
        let deleted = call("delete_item", json!({ "key": "T-2" })).await.unwrap();
        assert_eq!(deleted["kind"], "task");
        let error = call("delete_item", json!({ "key": "T-2" })).await;
        assert_eq!(error.unwrap_err().1, "item T-2 not found");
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
