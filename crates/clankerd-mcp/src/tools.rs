use rmcp::model::{JsonObject, Tool as McpTool};
use serde_json::{Value, json};

pub(crate) struct Tool {
    pub mcp: McpTool,
    pub action: Action,
}

pub(crate) enum Action {
    Command { resource: String, action: String },
    Exec,
    ExecResult,
}

pub(crate) fn catalogue() -> Vec<Tool> {
    let contract = clankerd_commands::describe_contract();
    let mut tools = Vec::new();
    for resource in children(&contract["command"]) {
        let name = resource["name"].as_str().expect("command name");
        if !matches!(name, "machine" | "image" | "network" | "volume") {
            continue;
        }
        for action in children(resource) {
            let action_name = action["name"].as_str().expect("action name");
            let mut schema = input_schema(action);
            let mut description = action["summary"].as_str().unwrap_or("").to_owned();
            let kind = match (name, action_name) {
                ("machine", "exec") => {
                    schema = crate::jobs::exec_schema(schema);
                    Action::Exec
                }
                (resource, action) => Action::Command {
                    resource: resource.into(),
                    action: action.into(),
                },
            };
            match (name, action_name) {
                ("machine", "run") => {
                    description = "Run a workload and remove the machine when it exits. Set detach to true to keep the machine running.".into();
                    schema["properties"]["timeout_seconds"] = crate::run::timeout_schema();
                }
                ("machine", "inspect") => {
                    description = "Inspect machine configuration and state.".into();
                }
                _ => {}
            }
            tools.push(tool(name, action_name, kind, &description, schema));
        }
    }
    tools.push(tool(
        "machine",
        "exec_result",
        Action::ExecResult,
        "Read output, check status, or cancel a job using the job_id from machine_exec.",
        crate::jobs::result_schema(),
    ));
    tools
}

fn children(value: &Value) -> &[Value] {
    value["commands"].as_array().expect("command children")
}

fn tool(resource: &str, name: &str, action: Action, description: &str, schema: Value) -> Tool {
    Tool {
        mcp: McpTool::new(
            format!("{resource}_{name}"),
            description.to_owned(),
            schema.as_object().expect("object schema").clone(),
        ),
        action,
    }
}

fn input_schema(action: &Value) -> Value {
    let mut properties = JsonObject::new();
    let mut required = Vec::new();
    for arg in action["arguments"].as_array().expect("action arguments") {
        let name = arg["name"].as_str().expect("argument name");
        if arg["hidden"] == true || matches!(name, "output" | "no_trunc" | "interactive" | "tty") {
            continue;
        }
        let input = &arg["input"];
        let mut item = match input["type"].as_str() {
            Some("integer" | "boolean") => input.clone(),
            Some("size") => json!({
                "anyOf": [
                    {"type":"integer","minimum":1},
                    {"type":"string","description":input["grammar"]}
                ]
            }),
            _ => json!({"type":"string"}),
        };
        if let Some(values) = arg["values"].as_array() {
            item["enum"] = json!(values);
        }
        let mut schema = if arg["repetition"] == "accumulate" {
            let mut schema = json!({"type":"array","items":item});
            if arg["required"] == true {
                schema["minItems"] = 1.into();
            }
            schema
        } else {
            item
        };
        let mut description = arg["summary"].as_str().unwrap_or_default().to_owned();
        match input["type"].as_str() {
            Some("mount") => {
                let syntax = input["syntax"].as_str().expect("mount syntax");
                let target = input["target"].as_str().expect("mount target");
                let source = input["bind_source"].as_str().expect("bind source");
                description.push_str(&format!(
                    " Format: {syntax}. Target: {target}. Bind source: {source}."
                ));
            }
            Some("socket_binding") => {
                let syntax = input["syntax"].as_str().expect("socket syntax");
                let endpoints = input["endpoints"].as_str().expect("socket endpoints");
                description.push_str(&format!(" Format: {syntax}. Endpoints: {endpoints}."));
            }
            Some("restart_policy") => {
                let values = input["values"].as_array().expect("restart policies");
                let values = values
                    .iter()
                    .map(|value| value.as_str().expect("restart policy"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let retry_count = input["retry_count"]
                    .as_str()
                    .expect("restart retry count type");
                description.push_str(&format!(" Values: {values}. N is a {retry_count}."));
            }
            Some("IPv4 CIDR") => {
                let constraints = input["constraints"].as_str().expect("subnet constraints");
                description.push_str(&format!(" IPv4 CIDR constraints: {constraints}."));
            }
            _ => {}
        }
        if !description.is_empty() {
            schema["description"] = json!(description);
        }
        if arg["required"] == true {
            required.push(name);
        }
        properties.insert(name.to_owned(), schema);
    }
    json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})
}
