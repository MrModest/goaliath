use std::sync::Arc;

use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
        ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    },
    service::RequestContext,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
    },
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sqlx::SqlitePool;

use crate::{
    db::{self, Error, Kind, Result},
    logic::today,
    pages,
    writes::{self, entity_schema, object_schema},
};

const INSTRUCTIONS: &str = "The hierarchy is Goal > Project > Task > Step. Projects can nest, tasks can have no parent, and routines belong to a goal or project. Pinning a step puts it in Focus. Pinning a task puts it on the Board.";
const ITEM_KINDS: &[Kind] = &[Kind::Goal, Kind::Project, Kind::Task, Kind::Routine];
const UPDATE_KINDS: &[Kind] = &[
    Kind::Goal,
    Kind::Project,
    Kind::Task,
    Kind::Step,
    Kind::Routine,
];

pub struct Mcp(SqlitePool);

pub fn service(pool: SqlitePool) -> StreamableHttpService<Mcp, LocalSessionManager> {
    StreamableHttpService::new(
        move || Ok(Mcp(pool.clone())),
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default().disable_allowed_hosts(),
    )
}

fn tool(name: &'static str, description: &str, schema: Value) -> Tool {
    Tool::new(
        name,
        format!("{description} {INSTRUCTIONS}"),
        schema.as_object().unwrap().clone(),
    )
}

fn tools() -> Vec<Tool> {
    let empty = object_schema(json!({}), &[]);
    let item = json!({ "kind": { "enum": ITEM_KINDS }, "id": { "type": "integer" } });
    let mut add_step = entity_schema(Kind::Step, true);
    add_step["properties"]["task_id"] = json!({ "type": "integer" });
    add_step["required"]
        .as_array_mut()
        .unwrap()
        .push(json!("task_id"));
    let mut add_comment = item.clone();
    add_comment["body"] = json!({ "type": "string" });
    let mut update = object_schema(
        json!({
            "kind": { "enum": UPDATE_KINDS }, "id": { "type": "integer" }, "changes": { "type": "object" },
        }),
        &["kind", "id", "changes"],
    );
    update["allOf"] = json!(
        UPDATE_KINDS
            .iter()
            .map(|&kind| json!({
                "if": { "properties": { "kind": { "const": kind } }, "required": ["kind"] },
                "then": { "properties": { "changes": entity_schema(kind, false) } },
            }))
            .collect::<Vec<_>>()
    );

    vec![
        tool(
            "get_focus",
            "Get Focus for today.",
            object_schema(
                json!({
                    "env_id": { "type": "integer" }, "show_done": { "type": "boolean" },
                }),
                &[],
            ),
        ),
        tool(
            "get_backlog",
            "Get open tasks and projects by backlog list.",
            empty.clone(),
        ),
        tool("list_goals", "List goals by status.", empty.clone()),
        tool(
            "list_routines",
            "List routines by status with this week's ticks.",
            empty.clone(),
        ),
        tool("list_environments", "List step environments.", empty),
        tool(
            "get_item",
            "Get a goal, project, task or routine with its details.",
            object_schema(item, &["kind", "id"]),
        ),
        tool(
            "search_tasks",
            "Find open tasks by name. An empty query returns recent tasks.",
            object_schema(
                json!({
                    "q": { "type": "string" },
                }),
                &["q"],
            ),
        ),
        tool(
            "create_goal",
            "Create a goal.",
            entity_schema(Kind::Goal, true),
        ),
        tool(
            "create_project",
            "Create a project under a goal or project.",
            entity_schema(Kind::Project, true),
        ),
        tool(
            "create_task",
            "Create a task with an optional parent.",
            entity_schema(Kind::Task, true),
        ),
        tool(
            "create_routine",
            "Create a routine under a goal or project with an optional schedule.",
            entity_schema(Kind::Routine, true),
        ),
        tool(
            "add_step",
            "Append a step to a task with optional environment_ids.",
            add_step,
        ),
        tool(
            "update_item",
            "Patch a goal, project, task, step or routine. Omitted fields keep their values and null clears nullable fields. A step’s environment_ids replaces its entire environment set.",
            update,
        ),
        tool(
            "add_comment",
            "Add a Markdown comment to a goal, project, task or routine.",
            object_schema(add_comment, &["kind", "id", "body"]),
        ),
        tool(
            "tick_routine",
            "Set or clear a routine tick. The date defaults to today.",
            object_schema(
                json!({
                    "routine_id": { "type": "integer" },
                    "date": { "type": "string", "format": "date" },
                    "value": { "enum": ["check", "failed", "skipped", "clear"] },
                }),
                &["routine_id", "value"],
            ),
        ),
    ]
}

fn argument<T: DeserializeOwned>(args: &Value, key: &str) -> Result<T> {
    serde_json::from_value(args[key].clone())
        .map_err(|error| Error::invalid(format!("Invalid {key}: {error}")))
}

fn kind(args: &Value, allowed: &[Kind]) -> Result<Kind> {
    let kind = argument(args, "kind")?;
    if !allowed.contains(&kind) {
        return Err(Error::invalid("Invalid item kind"));
    }
    Ok(kind)
}

impl Mcp {
    async fn call(&self, name: &str, mut args: Value) -> Result<Value> {
        let pool = &self.0;
        match name {
            "get_focus" => {
                pages::focus(
                    pool,
                    argument(&args, "env_id")?,
                    argument::<Option<bool>>(&args, "show_done")?.unwrap_or_default(),
                )
                .await
            }
            "get_backlog" => pages::backlog(pool).await,
            "list_goals" => pages::goals(pool).await,
            "list_routines" => pages::routines(pool).await,
            "list_environments" => Ok(json!(db::environments(pool).await?)),
            "get_item" => {
                pages::detail(pool, kind(&args, ITEM_KINDS)?, argument(&args, "id")?).await
            }
            "search_tasks" => pages::search_tasks(pool, &argument::<String>(&args, "q")?).await,
            "create_goal" => writes::create(pool, Kind::Goal, args).await,
            "create_project" => writes::create(pool, Kind::Project, args).await,
            "create_task" => writes::create(pool, Kind::Task, args).await,
            "create_routine" => writes::create(pool, Kind::Routine, args).await,
            "add_step" => {
                let task_id = argument(&args, "task_id")?;
                args.as_object_mut().unwrap().remove("task_id");
                writes::add_step(pool, task_id, args).await
            }
            "update_item" => {
                writes::update(
                    pool,
                    kind(&args, UPDATE_KINDS)?,
                    argument(&args, "id")?,
                    args["changes"].take(),
                )
                .await
            }
            "add_comment" => {
                let owner = kind(&args, ITEM_KINDS)?;
                let id = argument(&args, "id")?;
                writes::add_comment(pool, owner, id, json!({ "body": args["body"] })).await
            }
            "tick_routine" => {
                let day = argument::<Option<String>>(&args, "date")?
                    .map(|value| writes::date(&value))
                    .transpose()?
                    .unwrap_or_else(today);
                let value: String = argument(&args, "value")?;
                Ok(json!(
                    writes::tick(
                        pool,
                        argument(&args, "routine_id")?,
                        day,
                        (value != "clear").then_some(value.as_str())
                    )
                    .await?
                ))
            }
            _ => Err(Error::invalid(format!("Unknown tool {name}"))),
        }
    }
}

impl ServerHandler for Mcp {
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
