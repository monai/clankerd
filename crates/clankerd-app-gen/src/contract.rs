use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    String,
    Integer,
    Bool,
    StringList,
    Object,
    Other,
}

pub struct Node {
    pub kind: Kind,
    pub nullable: bool,
}

/// What the contract says about one argument, for the forms.
pub struct Detail {
    pub required: bool,
    pub default: Option<String>,
    pub values: Vec<String>,
    /// The command line's long option, absent for an operand.
    pub flag: Option<String>,
}

pub struct Action {
    pub arguments: Vec<String>,
    pub details: BTreeMap<String, Detail>,
    pub schema: Option<String>,
}

pub struct Contract {
    pub resources: Vec<String>,
    pub actions: BTreeMap<String, Action>,
    pub results: BTreeMap<String, Node>,
}

impl Contract {
    pub fn read(contract: &Value) -> Result<Self, String> {
        let mut resources = Vec::new();
        let mut actions = BTreeMap::new();
        for resource in commands(&contract["command"])? {
            let resource_name = text(&resource["name"], "resource name")?;
            if contract["aliases"].as_array().is_some_and(|aliases| {
                aliases
                    .iter()
                    .any(|alias| alias["shortcut"] == resource_name.as_str())
            }) {
                continue;
            }
            resources.push(resource_name.clone());
            for action in commands(resource)? {
                let name = text(&action["name"], "action name")?;
                let mut arguments = Vec::new();
                let mut details = BTreeMap::new();
                for argument in action["arguments"]
                    .as_array()
                    .ok_or("contract: no arguments")?
                {
                    let name = text(&argument["name"], "argument name")?;
                    let scalar = |value: &Value| match value {
                        Value::String(text) => Some(text.clone()),
                        Value::Number(number) => Some(number.to_string()),
                        _ => None,
                    };
                    details.insert(
                        name.clone(),
                        Detail {
                            required: argument["required"] == true,
                            default: scalar(&argument["effective_default"]["value"]),
                            flag: argument["long"].as_str().map(|long| format!("--{long}")),
                            values: argument["values"]
                                .as_array()
                                .map(|values| values.iter().filter_map(scalar).collect())
                                .unwrap_or_default(),
                        },
                    );
                    arguments.push(name);
                }
                actions.insert(
                    format!("{resource_name}.{name}"),
                    Action {
                        arguments,
                        details,
                        schema: action["result"]["schema"].as_str().map(str::to_owned),
                    },
                );
            }
        }
        let mut results = BTreeMap::new();
        for (schema, root) in contract["schemas"]
            .as_object()
            .ok_or("contract: no schemas")?
        {
            results.insert(schema.clone(), node(root, true));
            walk(root, root, schema, &mut results);
        }
        Ok(Self {
            resources,
            actions,
            results,
        })
    }
}

fn commands(node: &Value) -> Result<&Vec<Value>, String> {
    node["commands"]
        .as_array()
        .ok_or_else(|| "contract: no commands array".to_owned())
}

fn text(value: &Value, what: &str) -> Result<String, String> {
    value
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("contract: missing {what}"))
}

fn resolve<'a>(root: &'a Value, schema: &'a Value) -> &'a Value {
    if let Some(reference) = schema["$ref"].as_str() {
        return resolve(
            root,
            &root["$defs"][reference.trim_start_matches("#/$defs/")],
        );
    }
    if let Some(branches) = schema["anyOf"].as_array()
        && let Some(branch) = branches.iter().find(|branch| branch["type"] != "null")
    {
        return resolve(root, branch);
    }
    schema
}

fn nullable(schema: &Value) -> bool {
    schema["type"]
        .as_array()
        .is_some_and(|types| types.iter().any(|t| t == "null"))
        || schema["anyOf"]
            .as_array()
            .is_some_and(|b| b.iter().any(|b| b["type"] == "null"))
}

fn node(schema: &Value, root: bool) -> Node {
    let kind = if schema["properties"].is_object() {
        Kind::Object
    } else {
        let types = schema["type"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| vec![schema["type"].clone()]);
        let kind = types.iter().find(|t| *t != "null").and_then(Value::as_str);
        match kind {
            Some("string") => Kind::String,
            Some("integer") => Kind::Integer,
            Some("boolean") => Kind::Bool,
            Some("array") if schema["items"]["type"] == "string" => Kind::StringList,
            _ => Kind::Other,
        }
    };
    Node {
        kind,
        nullable: !root && nullable(schema),
    }
}

fn walk(root: &Value, schema: &Value, path: &str, out: &mut BTreeMap<String, Node>) {
    let Some(properties) = schema["properties"].as_object() else {
        return;
    };
    for (name, property) in properties {
        let child = format!("{path}.{name}");
        let resolved = resolve(root, property);
        let mut entry = node(resolved, false);
        entry.nullable = nullable(property) || entry.nullable;
        out.insert(child.clone(), entry);
        walk(root, resolved, &child, out);
    }
}
