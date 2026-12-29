mod config;
mod self_update;

use clap::builder::{PossibleValuesParser, TypedValueParser, ValueParser};
use clap::{Arg, ArgAction, Command};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::error::Error;
use std::ffi::OsString;
use std::io::{self, Write};
use std::process::ExitCode;
use std::time::Duration;

const NAME: &str = env!("CARGO_PKG_NAME");
const VERSION: &str = include_str!("../../../version.txt").trim_ascii();
const PROTOCOL: &str = "2026-07-28";
type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

fn rpc(agent: &ureq::Agent, endpoint: &str, method: &str, mut params: Value) -> Result<Value> {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": PROTOCOL,
        "io.modelcontextprotocol/clientCapabilities": {},
        "io.modelcontextprotocol/clientInfo": { "name": NAME, "version": VERSION }
    });
    let mut request = agent
        .post(endpoint)
        .header("MCP-Protocol-Version", PROTOCOL)
        .header("Mcp-Method", method)
        .header("Accept", "application/json, text/event-stream");
    if let Some(name) = params["name"].as_str() {
        request = request.header("Mcp-Name", name);
    }
    let mut response = request.send_json(json!({
        "jsonrpc": "2.0", "id": 1, "method": method, "params": params
    }))?;
    let status = response.status();
    let body = response.body_mut().read_to_string()?;
    let message = serde_json::from_str::<Value>(&body);
    if let Ok(message) = &message
        && let Some(error) = message.get("error")
    {
        return Err(format!("JSON-RPC error: {error}").into());
    }
    if !status.is_success() {
        return Err(format!("HTTP {status}: {body}").into());
    }
    message?
        .get_mut("result")
        .map(Value::take)
        .ok_or_else(|| "Missing JSON-RPC result".into())
}

fn list_tools(agent: &ureq::Agent, endpoint: &str) -> Result<BTreeMap<String, Value>> {
    let mut tools = BTreeMap::new();
    let mut params = json!({});
    loop {
        let mut page = rpc(agent, endpoint, "tools/list", params)?;
        let entries = page["tools"].as_array_mut().ok_or("Missing tool list")?;
        for entry in entries {
            let name = entry["name"].as_str().ok_or("Missing tool name")?;
            tools.insert(name.replace('_', "-"), entry.take());
        }
        let Some(cursor) = page["nextCursor"].as_str() else {
            return Ok(tools);
        };
        params = json!({ "cursor": cursor });
    }
}

fn parse_json(value: &str, kind: &str) -> Result<Value> {
    let parsed: Value = serde_json::from_str(value)?;
    let valid = match kind {
        "array" => parsed.is_array(),
        "object" => parsed.is_object(),
        "number" => parsed.is_number(),
        _ => true,
    };
    if !valid {
        return Err(format!("Expected JSON of type {kind}").into());
    }
    Ok(parsed)
}

fn field_parser(schema: &Value, nullable: bool) -> ValueParser {
    if let Some(choices) = schema["enum"].as_array() {
        let mut choices: Vec<_> = choices
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        if nullable {
            choices.push("null".into());
        }
        return PossibleValuesParser::new(choices)
            .map(move |value| {
                if nullable && value == "null" {
                    Value::Null
                } else {
                    Value::String(value)
                }
            })
            .into();
    }
    let kind = schema["type"].as_str().unwrap_or_default().to_owned();
    ValueParser::new(move |value: &str| -> Result<Value> {
        if nullable && value == "null" {
            return Ok(Value::Null);
        }
        Ok(match kind.as_str() {
            "integer" => json!(value.parse::<i64>()?),
            "boolean" => json!(value.parse::<bool>()?),
            "string" => json!(value),
            _ => parse_json(value, &kind)?,
        })
    })
}

fn tool_command(name: &str, tool: &Value) -> Command {
    let input = &tool["inputSchema"];
    let mut command = Command::new(name.to_owned());
    if let Some(description) = tool["description"].as_str() {
        command = command.about(description.to_owned());
    }
    let mut raw = Arg::new("json")
        .long("json")
        .value_name("OBJECT")
        .help("Pass the tool arguments as a JSON object")
        .value_parser(ValueParser::new(|value: &str| parse_json(value, "object")));
    if let Some(properties) = input["properties"].as_object() {
        for (key, property) in properties {
            let variants = property["anyOf"].as_array();
            let nullable = variants
                .is_some_and(|variants| variants.iter().any(|variant| variant["type"] == "null"));
            let schema = variants
                .and_then(|variants| variants.iter().find(|variant| variant["type"] != "null"))
                .unwrap_or(property);
            let mut arg = Arg::new(key.to_owned())
                .long(key.replace('_', "-"))
                .allow_negative_numbers(matches!(
                    schema["type"].as_str(),
                    Some("integer" | "number")
                ))
                .value_parser(field_parser(schema, nullable));
            if let Some(description) = schema["description"].as_str() {
                arg = arg.help(description.to_owned());
            }
            if input["required"]
                .as_array()
                .is_some_and(|required| required.iter().any(|field| field == key))
            {
                arg = arg.required_unless_present("json");
            }
            raw = raw.conflicts_with(key.to_owned());
            command = command.arg(arg);
        }
    }
    command.arg(raw)
}

fn url_arg() -> Arg {
    Arg::new("url")
        .long("url")
        .global(true)
        .env("GOALIATH_URL")
        .help("Base URL of the Goaliath server")
}

fn bootstrap(argv: &[OsString]) -> (Vec<OsString>, bool) {
    // Read the global URL before fetching the tool schemas for the full parser.
    let mut url_args = vec![argv[0].clone()];
    let mut subcommand = None;
    let mut version = false;
    let mut args = argv[1..].iter().peekable();
    while let Some(arg) = args.next() {
        if arg == "--" {
            break;
        }
        if arg == "--url" {
            url_args.push(arg.clone());
            if args
                .peek()
                .is_some_and(|next| !next.to_string_lossy().starts_with('-'))
            {
                url_args.extend(args.next().cloned());
            }
        } else if arg.to_string_lossy().starts_with("--url=") {
            url_args.push(arg.clone());
        } else if subcommand.is_none() && (arg == "--version" || arg == "-V") {
            version = true;
        } else if subcommand.is_none() && !arg.to_string_lossy().starts_with('-') {
            subcommand = Some(arg);
        }
    }
    // Local commands run without fetching tools from the server.
    (
        url_args,
        subcommand.map_or(version, |name| name == "config" || name == "self-update"),
    )
}

fn run() -> Result<ExitCode> {
    let argv: Vec<_> = std::env::args_os().collect();
    let (url_args, local_command) = bootstrap(&argv);
    let mut command = Command::new(NAME)
        .version(VERSION)
        .about("Run Goaliath MCP tools")
        .subcommand_required(true)
        .arg_required_else_help(true)
        .arg(url_arg())
        .arg(
            Arg::new("raw")
                .long("raw")
                .global(true)
                .action(ArgAction::SetTrue)
                .help("Print the text exactly as received"),
        )
        .subcommand(Command::new("tools").about("List tools and their annotations"))
        .subcommand(config::command())
        .subcommand(self_update::command());
    if local_command {
        let matches = command.get_matches_from(argv);
        let (name, args) = matches.subcommand().expect("local subcommand");
        match name {
            "config" => config::run(args)?,
            "self-update" => self_update::run(args)?,
            _ => unreachable!("unknown local command"),
        }
        return Ok(ExitCode::SUCCESS);
    }
    let bootstrap = Command::new(NAME).arg(url_arg()).get_matches_from(url_args);
    let endpoint = config::endpoint(bootstrap.get_one("url"))?;
    let agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .new_agent();
    let tools = list_tools(&agent, &endpoint)?;
    for (name, tool) in &tools {
        if name != "self-update" {
            command = command.subcommand(tool_command(name, tool));
        }
    }
    let matches = command.get_matches_from(argv);
    let (name, args) = matches.subcommand().expect("subcommand is required");
    if name == "tools" {
        for (name, tool) in &tools {
            let annotation = &tool["annotations"];
            let access = match (
                annotation["readOnlyHint"].as_bool(),
                annotation["destructiveHint"].as_bool(),
            ) {
                (Some(true), _) => "read-only",
                (_, Some(true)) => "destructive",
                (Some(false), Some(false)) => "write",
                _ => "unspecified",
            };
            let title = annotation["title"]
                .as_str()
                .or(tool["title"].as_str())
                .unwrap_or_default();
            println!("{name:20} {access:12} {title}");
        }
        return Ok(ExitCode::SUCCESS);
    }
    let tool = &tools[name];
    let arguments = args.get_one::<Value>("json").cloned().unwrap_or_else(|| {
        Value::Object(
            tool["inputSchema"]["properties"]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(key, _)| {
                    args.get_one::<Value>(key)
                        .map(|value| (key.clone(), value.clone()))
                })
                .collect(),
        )
    });
    let result = rpc(
        &agent,
        &endpoint,
        "tools/call",
        json!({ "name": tool["name"], "arguments": arguments }),
    )?;
    let failed = result["isError"].as_bool().unwrap_or(false);
    let mut output: Box<dyn Write> = if failed {
        Box::new(io::stderr().lock())
    } else {
        Box::new(io::stdout().lock())
    };
    for block in result["content"].as_array().into_iter().flatten() {
        if block["type"] != "text" {
            continue;
        }
        let text = block["text"].as_str().ok_or("Missing tool result text")?;
        if matches.get_flag("raw") {
            output.write_all(text.as_bytes())?;
        } else if let Ok(json) = serde_json::from_str::<Value>(text) {
            writeln!(output, "{}", serde_json::to_string_pretty(&json)?)?;
        } else {
            writeln!(output, "{text}")?;
        }
    }
    Ok(if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

fn main() -> ExitCode {
    run().unwrap_or_else(|error| {
        eprintln!("{error}");
        ExitCode::FAILURE
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::error::ErrorKind;

    #[test]
    fn schema_controls_flag_types_and_required_arguments() {
        let schema = json!({
            "inputSchema": {
                "properties": {
                    "parent_id": {"type": "integer"},
                    "pinned": {"type": "boolean"},
                    "status": {"type": "string", "enum": ["open", "done"]},
                    "steps": {"type": "array"},
                    "parent": {"anyOf": [{"type": "object"}, {"type": "null"}]}
                },
                "required": ["parent_id"]
            }
        });
        let command = tool_command("example", &schema);
        let args = command
            .clone()
            .try_get_matches_from([
                "example",
                "--parent-id",
                "-3",
                "--pinned",
                "true",
                "--status",
                "done",
                "--steps",
                r#"[{"text":"step"}]"#,
                "--parent",
                "null",
            ])
            .unwrap();
        assert_eq!(args.get_one::<Value>("parent_id"), Some(&json!(-3)));
        assert_eq!(args.get_one::<Value>("pinned"), Some(&json!(true)));
        assert_eq!(args.get_one::<Value>("status"), Some(&json!("done")));
        assert_eq!(
            args.get_one::<Value>("steps"),
            Some(&json!([{"text": "step"}]))
        );
        assert_eq!(args.get_one::<Value>("parent"), Some(&Value::Null));
        assert_eq!(
            command
                .clone()
                .try_get_matches_from(["example"])
                .unwrap_err()
                .kind(),
            ErrorKind::MissingRequiredArgument
        );
        assert_eq!(
            command
                .clone()
                .try_get_matches_from(["example", "--parent-id", "3", "--status", "bad"])
                .unwrap_err()
                .kind(),
            ErrorKind::InvalidValue
        );
        let raw = command
            .try_get_matches_from(["example", "--json", r#"{"parent_id":3}"#])
            .unwrap();
        assert_eq!(raw.get_one::<Value>("json"), Some(&json!({"parent_id": 3})));
    }
}
