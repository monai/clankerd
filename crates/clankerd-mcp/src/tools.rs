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
            let description = action["summary"].as_str().unwrap_or("");
            if (name, action_name) == ("machine", "run") {
                schema["properties"]["timeout_seconds"] = crate::run::timeout_schema();
            }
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
            tools.push(tool(name, action_name, kind, description, schema));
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
    let mut constraints = Vec::new();
    let arguments = action["arguments"].as_array().expect("action arguments");
    for arg in arguments {
        let name = arg["name"].as_str().expect("argument name");
        if arg["hidden"] == true || matches!(name, "output" | "no_trunc" | "interactive" | "tty") {
            continue;
        }
        let input = &arg["input"];
        let mut item = match input["type"].as_str() {
            Some("integer" | "boolean") => input.clone(),
            Some("size") => json!({
                "anyOf": [
                    {"type":"integer","minimum":input["minimum"]},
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
        if !description.is_empty() && !description.ends_with('.') {
            description.push('.');
        }
        match input["type"].as_str() {
            Some("mount") => {
                let syntax = input["syntax"].as_str().expect("mount syntax");
                let target = input["target"].as_str().expect("mount target");
                let source = input["bind_source"].as_str().expect("bind source");
                let readonly = input["readonly"].as_str().expect("readonly scope");
                description.push_str(&format!(
                    " Use {syntax}. The target must be an {target}. {source}. {readonly}."
                ));
                let semantics = &input["semantics"];
                if name == "volume" {
                    let shorthand = semantics["shorthand"]
                        .as_str()
                        .expect("shorthand bind semantics");
                    description
                        .push_str(&format!(" {shorthand}. Use mount for complete semantics."));
                } else {
                    let default = semantics["default"]
                        .as_str()
                        .expect("default bind semantics");
                    let simplified = semantics["simplified"]
                        .as_str()
                        .expect("simplified bind semantics");
                    let complete = semantics["complete"]
                        .as_str()
                        .expect("complete bind semantics");
                    description.push_str(&format!(
                        " Bind semantics default to {default}. {simplified}. {complete}."
                    ));
                }
            }
            Some("socket_binding") => {
                let syntax = input["syntax"].as_str().expect("socket syntax");
                let endpoints = input["endpoints"].as_str().expect("socket endpoints");
                description.push_str(&format!(" Use {syntax} with {endpoints}."));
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
                description.push_str(&format!(" Choose one of {values}. N is a {retry_count}."));
            }
            Some("IPv4 CIDR") => {
                let constraints = input["constraints"].as_str().expect("subnet constraints");
                description.push_str(&format!(" Use an IPv4 CIDR ({constraints})."));
            }
            _ => {}
        }
        if let Some(requires) = arg["condition"]["requires"].as_object() {
            let properties: JsonObject = requires
                .iter()
                .map(|(field, value)| (field.clone(), json!({"const":value})))
                .collect();
            let mut trigger = json!({"required":[name]});
            if let Some(exception) = arg["condition"].get("unless_value") {
                trigger["properties"] = json!({name:{"not":{"const":exception}}});
            }
            constraints.push(json!({
                "if":trigger,
                "then":{"required":requires.keys().collect::<Vec<_>>(), "properties":properties}
            }));
            for (field, value) in requires {
                description.push_str(&format!(" Requires {field}={value}"));
                if let Some(exception) = arg["condition"]["unless_value"].as_str() {
                    description.push_str(&format!(" unless set to {exception}"));
                }
                description.push('.');
            }
        }
        if !description.is_empty() {
            schema["description"] = json!(description);
        }
        if arg["required"] == true {
            required.push(name);
        }
        properties.insert(name.to_owned(), schema);
    }
    let mut conflicts = Vec::new();
    for arg in arguments {
        let name = arg["name"].as_str().expect("argument name");
        for conflict in arg["conflicts"].as_array().expect("argument conflicts") {
            let other = conflict.as_str().expect("conflicting argument name");
            if name < other && properties.contains_key(name) && properties.contains_key(other) {
                conflicts.push(json!({"required":[name, other]}));
            }
        }
    }
    let mut schema = json!({"type":"object","properties":properties,"required":required,"additionalProperties":false});
    if !conflicts.is_empty() {
        constraints.push(json!({"not":{"anyOf": conflicts}}));
    }
    if !constraints.is_empty() {
        schema["allOf"] = json!(constraints);
    }
    schema
}
