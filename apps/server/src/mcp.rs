use std::{borrow::Cow, sync::Arc};

use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
        ListToolsResult, PaginatedRequestParams, ProtocolVersion, ServerCapabilities, ServerConfig,
        Tool,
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
    pages,
    writes::{self, argument, entity_schema, object_schema},
};

const INSTRUCTIONS: &str = "The hierarchy is Goal > Project > Task > Step. Projects can nest, tasks can have no parent, and routines belong to a goal or project. Pinning a step puts it in Focus. Pinning a task puts it on the Board.";
const ITEM_KINDS: &[Kind] = &[Kind::Goal, Kind::Project, Kind::Task, Kind::Routine];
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
        "Patch a project. Use {kind, id} for its parent or backlog_list_id to append to a list (null for general).",
    ),
    (
        "update_task",
        Kind::Task,
        "Patch a task, including its Board pin, backlog list, parent ({kind, id}) or deadline (YYYY-MM-DD). Null clears optional fields or moves the task to the general backlog for backlog_list_id.",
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

pub struct Mcp(SqlitePool);

pub fn service(pool: SqlitePool) -> StreamableHttpService<Mcp, NeverSessionManager> {
    StreamableHttpService::new(
        move || Ok(Mcp(pool.clone())),
        Arc::new(NeverSessionManager::default()),
        StreamableHttpServerConfig::default()
            .disable_allowed_hosts()
            .with_legacy_session_mode(false)
            .with_stateless_protocol_metadata_required(true)
            .with_json_response(true),
    )
}

fn tool(name: &'static str, description: &str, schema: Value) -> Tool {
    Tool::new(
        name,
        description.to_owned(),
        schema.as_object().unwrap().clone(),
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

fn item_schema(kinds: &[Kind]) -> Value {
    object_schema(
        json!({
            "kind": { "type": "string", "enum": kinds },
            "id": { "type": "integer" },
        }),
        &["kind", "id"],
    )
}

fn tools() -> Vec<Tool> {
    let empty = object_schema(json!({}), &[]);
    let step = entity_schema(Kind::Step, true);
    let mut add_comment = item_schema(ITEM_KINDS);
    add_comment["properties"]["body"] = json!({ "type": "string" });
    add_comment["required"]
        .as_array_mut()
        .unwrap()
        .push(json!("body"));
    let mut tools = vec![
        tool(
            "get_focus",
            "Get today's due steps, routines and pinned steps, optionally filtered by step environment. Set compact to false for counts, routine week history and upcoming steps. Days not listed through today are skipped.",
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
            "List open projects and tasks in the general backlog and each named list, in display order.",
            empty.clone(),
        ),
        tool(
            "list_goals",
            "List goals by status with progress and descendant counts.",
            empty.clone(),
        ),
        tool(
            "list_routines",
            "List routines by status with their schedule, streak and current week's ticks. Days not listed through today are skipped.",
            empty.clone(),
        ),
        tool(
            "list_environments",
            "List environment IDs, names and emoji for tagging steps or filtering Focus.",
            empty,
        ),
        tool(
            "get_item",
            "Get a goal, project, task or routine with its details, such as project children, task steps or routine history. Routine days not listed through today are skipped.",
            item_schema(ITEM_KINDS),
        ),
        tool(
            "search_tasks",
            "Search only open tasks by name. An empty query returns up to 20 open tasks, most recently updated first.",
            object_schema(json!({ "q": { "type": "string" } }), &["q"]),
        ),
        tool(
            "create_goal",
            "Create a goal with an optional color, status and sidebar pin.",
            entity_schema(Kind::Goal, true),
        ),
        tool(
            "create_project",
            "Create a project under a goal or another project specified by parent {kind, id}.",
            entity_schema(Kind::Project, true),
        ),
        tool(
            "create_task",
            "Create a task with an optional deadline (YYYY-MM-DD) and backlog list. Set parent to {kind, id} or null for a standalone task.",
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
            with_id(step.clone(), "task_id"),
        ),
        tool(
            "add_steps",
            "Append steps to a task in array order as one transaction. Each step takes the same fields as add_step except task_id, which is supplied once for the batch.",
            with_id(
                object_schema(
                    json!({ "steps": { "type": "array", "items": step } }),
                    &["steps"],
                ),
                "task_id",
            ),
        ),
        tool(
            "list_comments",
            "List Markdown comments on a goal, project, task or routine, newest first.",
            item_schema(ITEM_KINDS),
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
            "Set a routine tick to success or fail, or use skip to delete the record. The YYYY-MM-DD date defaults to today. Returns the effective tick for that date, today's effective tick and the updated streak.",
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
            "delete_item",
            "Permanently delete an item and return counts of deleted rows by table. Goals and projects can only be deleted once their child projects, tasks and routines have been moved or deleted. Their comments are deleted with them. Deleting a task also deletes its steps, their environment assignments, and its comments. Deleting a routine also deletes its ticks and comments. Deleting a step also deletes its environment assignments.",
            item_schema(DELETABLE_KINDS),
        ),
    ];
    tools.extend(UPDATES.iter().map(|&(name, kind, description)| {
        tool(name, description, with_id(entity_schema(kind, false), "id"))
    }));
    tools
}

fn optional<T: DeserializeOwned>(args: &Value, key: &str, expected: &str) -> Result<Option<T>> {
    if args[key].is_null() {
        return Ok(None);
    }
    argument(args, key, expected).map(Some)
}

fn kind(args: &Value, tool: &str, allowed: &[Kind]) -> Result<Kind> {
    Kind::parse(
        &argument::<String>(args, "kind", "a string")?,
        &format!(" for {tool}"),
        allowed,
    )
}

impl Mcp {
    async fn call(&self, name: &str, mut args: Value) -> Result<Value> {
        let pool = &self.0;
        if let Some(&(_, kind, _)) = UPDATES.iter().find(|&&(tool, _, _)| tool == name) {
            let id = argument(&args, "id", "an integer")?;
            args.as_object_mut().unwrap().remove("id");
            return writes::update(pool, kind, id, args).await;
        }
        let id = || argument(&args, "id", "an integer");
        let task_id = || argument(&args, "task_id", "an integer");
        match name {
            "get_focus" => {
                pages::focus(
                    pool,
                    optional(&args, "env_id", "an integer")?,
                    optional::<bool>(&args, "show_done", "a boolean")?.unwrap_or_default(),
                    optional::<bool>(&args, "compact", "a boolean")?.unwrap_or(true),
                )
                .await
            }
            "get_backlog" => pages::backlog(pool).await,
            "list_goals" => pages::goals(pool).await,
            "list_routines" => pages::routines(pool).await,
            "list_environments" => Ok(json!(db::environments(pool).await?)),
            "get_item" => pages::detail(pool, kind(&args, name, ITEM_KINDS)?, id()?).await,
            "search_tasks" => {
                pages::search_tasks(pool, &argument::<String>(&args, "q", "a string")?).await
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
            "list_comments" => Ok(json!(
                db::comments(pool, kind(&args, name, ITEM_KINDS)?, id()?).await?
            )),
            "add_comment" => {
                let owner = kind(&args, name, ITEM_KINDS)?;
                writes::add_comment(pool, owner, id()?, json!({ "body": args["body"] })).await
            }
            "edit_comment" => {
                writes::update(pool, Kind::Comment, id()?, json!({ "body": args["body"] })).await
            }
            "delete_item" | "delete_comment" => {
                let kind = if name == "delete_comment" {
                    Kind::Comment
                } else {
                    kind(&args, name, DELETABLE_KINDS)?
                };
                let id = id()?;
                let deleted = writes::delete(pool, kind, id).await?;
                Ok(json!({ "kind": kind, "id": id, "deleted": deleted }))
            }
            "tick_routine" => {
                let day = optional::<String>(&args, "date", "a string")?
                    .map(|value| writes::date("date", &value))
                    .transpose()?;
                let value: String = argument(&args, "value", "a string")?;
                let id = argument(&args, "routine_id", "an integer")?;
                Ok(json!(writes::tick(pool, id, day, &value).await?))
            }
            _ => Err(Error::invalid(format!("Unknown tool {name}"))),
        }
    }
}

impl ServerHandler for Mcp {
    fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
        Cow::Borrowed(&[ProtocolVersion::V_2026_07_28])
    }

    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("goaliath", env!("CARGO_PKG_VERSION")))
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
            .await;
        Ok(match result {
            Ok(value) => CallToolResult::success(vec![ContentBlock::text(value.to_string())]),
            Err(error) => CallToolResult::error(vec![ContentBlock::text(error.1)]),
        }
        .into())
    }
}
