use rmcp::model::{JsonObject, Tool as McpTool};
use serde_json::{Value, json};

pub(crate) struct Tool {
    pub mcp: McpTool,
    pub resource: String,
    pub action: String,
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
            match (name, action_name) {
                ("machine", "exec") => schema = crate::jobs::exec_schema(schema),
                ("machine", "run") => {
                    description = "Run a machine and return bounded output, or leave it running in detached mode.".into();
                    schema["properties"]["timeout_seconds"] = crate::run::timeout_schema();
                }
                ("machine", "inspect") => {
                    description = "Inspect machine configuration and state.".into();
                }
                _ => {}
            }
            tools.push(tool(name, action_name, &description, schema));
        }
    }
    tools.push(tool(
        "machine",
        "exec_result",
        "Read status and output from an exec job, or cancel it.",
        crate::jobs::result_schema(),
    ));
    tools
}

fn children(value: &Value) -> &[Value] {
    value["commands"].as_array().expect("command children")
}

fn tool(resource: &str, action: &str, description: &str, schema: Value) -> Tool {
    Tool {
        mcp: McpTool::new(
            format!("{resource}_{action}"),
            description.to_owned(),
            schema.as_object().expect("object schema").clone(),
        ),
        resource: resource.into(),
        action: action.into(),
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
        if let Some(summary) = arg["summary"].as_str() {
            schema["description"] = json!(summary);
        }
        if arg["required"] == true {
            required.push(name);
        }
        properties.insert(name.to_owned(), schema);
    }
    json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})
}
