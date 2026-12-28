//! Codemod generating the `clankerd-ffi` crate from the contract.
//!
//! One exported function per canonical `(resource, action)` pair in
//! [`clankerd_commands::describe_contract`] (shortcuts excluded), one
//! typed argument record per command, typed results reused from the
//! commands crate, and the typed [`ClankerdError`] (see generated code).
//! Every function converts its record into a JSON argument map and runs
//! the same `parse_command` + `execute` path the CLI and MCP use, so a
//! contract change (a renamed flag, a new argument, a new result kind,
//! or a renamed/added/dropped field in a result schema) makes
//! generation fail until this file is extended. Stream commands
//! (`machine logs`, `machine exec`, foreground `machine run`) return
//! stream objects with `collect()` and `async next()`; exec and run
//! also expose a stdin writer. Output is deterministic: contract order,
//! no iteration over unordered collections.

use clankerd_commands::describe_contract;
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq)]
enum FieldKind {
    Bool,
    Integer,
    Size,
    String,
    VecString,
    PullPolicy,
    NetworkMode,
}

struct Field {
    id: String,
    rust: String,
    kind: FieldKind,
    required: bool,
}

struct CommandSpec {
    resource: String,
    action: String,
    summary: String,
    fields: Vec<Field>,
    result_kind: String,
    return_type: String,
}

pub fn generate() -> Result<String, String> {
    let contract = describe_contract();
    let mut specs = Vec::new();
    for resource in children(&contract["command"], "command")? {
        let Some(resource_name) = resource["name"].as_str() else {
            return Err("contract: resource without a name".to_owned());
        };
        if !matches!(resource_name, "machine" | "image" | "network" | "volume") {
            continue; // shortcuts live under the root, not under a resource
        }
        for action in children(resource, &format!("{resource_name} commands"))? {
            specs.push(spec(resource_name, action, &contract["schemas"])?);
        }
    }
    if specs.is_empty() {
        return Err("contract: no canonical commands found".to_owned());
    }
    format_source(&render(&specs))
}

/// Format the generated source with `rustfmt`, so the committed file
/// passes `cargo fmt --check` exactly as generated.
fn format_source(source: &str) -> Result<String, String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut rustfmt = Command::new("rustfmt")
        .args(["--edition", "2024"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("running rustfmt: {error}"))?;
    rustfmt
        .stdin
        .as_mut()
        .expect("rustfmt stdin")
        .write_all(source.as_bytes())
        .map_err(|error| format!("writing rustfmt input: {error}"))?;
    let output = rustfmt
        .wait_with_output()
        .map_err(|error| format!("waiting for rustfmt: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "rustfmt failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    String::from_utf8(output.stdout).map_err(|error| format!("rustfmt output: {error}"))
}

fn children<'a>(node: &'a Value, what: &str) -> Result<&'a [Value], String> {
    node["commands"]
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| format!("contract: {what} has no commands array"))
}

fn spec(resource: &str, action: &Value, schemas: &Value) -> Result<CommandSpec, String> {
    let action_name = action["name"]
        .as_str()
        .ok_or_else(|| format!("contract: {resource} action without a name"))?
        .to_owned();
    let summary = action["summary"]
        .as_str()
        .filter(|summary| !summary.is_empty())
        .ok_or_else(|| format!("contract: {resource} {action_name} has no summary"))?
        .replace('\n', " ");
    let result = &action["result"];
    let result_kind = result["kind"]
        .as_str()
        .ok_or_else(|| format!("contract: {resource} {action_name} has no result kind"))?
        .to_owned();
    let return_type = return_type(
        resource,
        &action_name,
        &result_kind,
        result["schema"].as_str(),
        schemas,
    )?;
    let mut fields = Vec::new();
    for argument in action["arguments"]
        .as_array()
        .ok_or_else(|| format!("contract: {resource} {action_name} has no arguments array"))?
    {
        if argument["name"].as_str() == Some("output") {
            continue; // the bridge returns typed results, not a format
        }
        fields.push(field(resource, &action_name, argument)?);
    }
    let mut seen = Vec::new();
    for field in &fields {
        if seen.contains(&field.rust) {
            return Err(format!(
                "contract: {resource} {action_name} maps two arguments to Rust field {}",
                field.rust
            ));
        }
        seen.push(field.rust.clone());
    }
    Ok(CommandSpec {
        resource: resource.to_owned(),
        action: action_name,
        summary,
        fields,
        result_kind,
        return_type,
    })
}

fn return_type(
    resource: &str,
    action: &str,
    kind: &str,
    schema: Option<&str>,
    schemas: &Value,
) -> Result<String, String> {
    // The return type is not just a name: pin the schema's title and
    // top-level field set from `contract["schemas"]`, so a renamed,
    // added or dropped result field fails generation even when the
    // schema name is unchanged.
    let check = |want: Option<&str>, title: &str, fields: &[&str]| -> Result<(), String> {
        if schema != want {
            return Err(format!(
                "contract: {resource} {action} result kind {kind} has schema {schema:?}, expected {want:?}; extend clankerd-ffi-gen"
            ));
        }
        let Some(name) = want else { return Ok(()) };
        let schema_doc = schemas.get(name).ok_or_else(|| {
            format!("contract: {resource} {action} has no schemas[{name:?}] entry")
        })?;
        if schema_doc.get("title").and_then(Value::as_str) != Some(title) {
            return Err(format!(
                "contract: {resource} {action} schema {name:?} title is {:?}, expected {title:?}; extend clankerd-ffi-gen",
                schema_doc.get("title")
            ));
        }
        let mut actual: Vec<&str> = schema_doc
            .get("properties")
            .and_then(Value::as_object)
            .map(|props| props.keys().map(String::as_str).collect())
            .ok_or_else(|| {
                format!("contract: {resource} {action} schema {name:?} has no properties object")
            })?;
        actual.sort_unstable();
        let mut expected_fields: Vec<&str> = fields.to_vec();
        expected_fields.sort_unstable();
        if actual != expected_fields {
            return Err(format!(
                "contract: {resource} {action} schema {name:?} fields are {actual:?}, expected {expected_fields:?}; extend clankerd-ffi-gen"
            ));
        }
        Ok(())
    };
    const OPERATION_FIELDS: &[&str] = &["error", "id", "success", "target"];
    const IMAGE_FIELDS: &[&str] = &["config", "id", "layers", "pulled", "references", "size"];
    const NETWORK_FIELDS: &[&str] = &[
        "bridge_interface",
        "created",
        "id",
        "ipv4",
        "ipv6",
        "mode",
        "name",
    ];
    const VOLUME_FIELDS: &[&str] = &["created", "disk_path", "disk_size", "name"];
    match kind {
        "list" => {
            let record = match (resource, schema) {
                ("machine", Some("machine_summary")) => {
                    check(
                        Some("machine_summary"),
                        "MachineSummaryRecord",
                        &[
                            "config",
                            "created",
                            "host_config",
                            "id",
                            "image_id",
                            "name",
                            "network_status",
                            "state",
                        ],
                    )?;
                    "MachineSummaryRecord"
                }
                ("image", Some("image")) => {
                    check(Some("image"), "ImageRecord", IMAGE_FIELDS)?;
                    "OciImageRecord"
                }
                ("network", Some("network")) => {
                    check(Some("network"), "VirtualNetworkRecord", NETWORK_FIELDS)?;
                    "VirtualNetworkRecord"
                }
                ("volume", Some("volume")) => {
                    check(Some("volume"), "VolumeRecord", VOLUME_FIELDS)?;
                    "VolumeRecord"
                }
                _ => {
                    return Err(format!(
                        "contract: {resource} {action} list result schema {schema:?} is not a known list record"
                    ));
                }
            };
            Ok(format!("Vec<{record}>"))
        }
        "inspect" => {
            let record = match (resource, schema) {
                ("machine", Some("machine")) => {
                    check(
                        Some("machine"),
                        "MachineRecord",
                        &[
                            "config",
                            "created",
                            "host_config",
                            "id",
                            "image_id",
                            "name",
                            "network_status",
                            "state",
                            "workload",
                        ],
                    )?;
                    "MachineRecord"
                }
                ("network", Some("network")) => {
                    check(Some("network"), "VirtualNetworkRecord", NETWORK_FIELDS)?;
                    "VirtualNetworkRecord"
                }
                ("volume", Some("volume")) => {
                    check(Some("volume"), "VolumeRecord", VOLUME_FIELDS)?;
                    "VolumeRecord"
                }
                _ => {
                    return Err(format!(
                        "contract: {resource} {action} inspect result schema {schema:?} is not a known inspect record"
                    ));
                }
            };
            Ok(format!("Vec<{record}>"))
        }
        "mutation" => {
            check(Some("operation"), "Operation", OPERATION_FIELDS)?;
            Ok("Vec<Operation>".to_owned())
        }
        "image" => {
            check(Some("image"), "ImageRecord", IMAGE_FIELDS)?;
            Ok("OciImageRecord".to_owned())
        }
        "stream" => match (resource, action) {
            ("machine", "logs") => Ok("MachineLogsStream".to_owned()),
            ("machine", "exec") => Ok("MachineExecStream".to_owned()),
            _ => Err(format!(
                "contract: {resource} {action} is a stream but is not machine logs or machine exec"
            )),
        },
        "run" => {
            check(Some("operation"), "Operation", OPERATION_FIELDS)?;
            Ok("MachineRunResult".to_owned())
        }
        other => Err(format!(
            "contract: {resource} {action} has unknown result kind {other:?}; extend clankerd-ffi-gen"
        )),
    }
}

fn field(resource: &str, action: &str, argument: &Value) -> Result<Field, String> {
    let id = argument["name"]
        .as_str()
        .ok_or_else(|| format!("contract: {resource} {action} argument without a name"))?
        .to_owned();
    let long = argument["long"].as_str();
    let rust = long.unwrap_or(&id).replace('-', "_");
    let required = argument["required"] == true;
    let accumulate = argument["repetition"] == "accumulate";
    let input_type = argument["input"]["type"]
        .as_str()
        .ok_or_else(|| format!("contract: {resource} {action} argument {id} has no input type"))?;
    let kind = match input_type {
        "boolean" => FieldKind::Bool,
        "integer" => FieldKind::Integer,
        "size" => FieldKind::Size,
        "string" => {
            if accumulate {
                FieldKind::VecString
            } else {
                FieldKind::String
            }
        }
        "pull_policy" => FieldKind::PullPolicy,
        "network_kind" => FieldKind::NetworkMode,
        "CIDR" | "mount" | "socket_binding" | "path" => {
            if !accumulate {
                return Err(format!(
                    "contract: {resource} {action} argument {id} of type {input_type} is not accumulate"
                ));
            }
            FieldKind::VecString
        }
        other => {
            return Err(format!(
                "contract: {resource} {action} argument {id} has unsupported input type {other:?}; extend clankerd-ffi-gen"
            ));
        }
    };
    Ok(Field {
        id,
        rust,
        kind,
        required,
    })
}

impl Field {
    fn rust_type(&self) -> String {
        match (self.kind, self.required) {
            (FieldKind::Bool, _) => "bool".to_owned(),
            (FieldKind::Integer, true) => if self.id == "cpus" { "u32" } else { "u64" }.to_owned(),
            (FieldKind::Integer, false) => if self.id == "cpus" {
                "Option<u32>"
            } else {
                "Option<u64>"
            }
            .to_owned(),
            (FieldKind::Size, true) => "u64".to_owned(),
            (FieldKind::Size, false) => "Option<u64>".to_owned(),
            (FieldKind::String, true) => "String".to_owned(),
            (FieldKind::String, false) => "Option<String>".to_owned(),
            (FieldKind::VecString, _) => "Vec<String>".to_owned(),
            (FieldKind::PullPolicy, true) => "PullPolicy".to_owned(),
            (FieldKind::PullPolicy, false) => "Option<PullPolicy>".to_owned(),
            (FieldKind::NetworkMode, true) => "NetworkMode".to_owned(),
            (FieldKind::NetworkMode, false) => "Option<NetworkMode>".to_owned(),
        }
    }

    fn insertion(&self) -> String {
        let key = format!("\"{}\"", self.id);
        match (self.kind, self.required) {
            (FieldKind::Bool, _)
            | (FieldKind::VecString, _)
            | (FieldKind::String, true)
            | (FieldKind::Integer, true)
            | (FieldKind::Size, true) => {
                format!(
                    "    map.insert({key}.to_owned(), serde_json::json!(args.{}));",
                    self.rust
                )
            }
            (FieldKind::PullPolicy, true) | (FieldKind::NetworkMode, true) => {
                format!(
                    "    map.insert({key}.to_owned(), serde_json::json!(args.{}.as_str()));",
                    self.rust
                )
            }
            (FieldKind::String, false) => format!(
                "    if let Some(value) = &args.{} {{\n        map.insert({key}.to_owned(), serde_json::json!(value));\n    }}",
                self.rust
            ),
            (FieldKind::Integer, false) | (FieldKind::Size, false) => format!(
                "    if let Some(value) = args.{} {{\n        map.insert({key}.to_owned(), serde_json::json!(value));\n    }}",
                self.rust
            ),
            (FieldKind::PullPolicy, false) | (FieldKind::NetworkMode, false) => format!(
                "    if let Some(value) = args.{} {{\n        map.insert({key}.to_owned(), serde_json::json!(value.as_str()));\n    }}",
                self.rust
            ),
        }
    }
}

fn fn_name(resource: &str, action: &str) -> String {
    format!("{resource}_{action}")
}

fn type_name(resource: &str, action: &str) -> String {
    let cap = |text: &str| {
        let mut chars = text.chars();
        match chars.next() {
            Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
            None => String::new(),
        }
    };
    format!("{}{}Args", cap(resource), cap(action))
}

fn render(specs: &[CommandSpec]) -> String {
    let mut out = String::new();
    out.push_str(HEADER);
    out.push_str(&format!(
        "pub const GENERATED_COMMANDS: &[(&str, &str)] = &[\n{}\n];\n\n",
        specs
            .iter()
            .map(|spec| format!("    (\"{}\", \"{}\"),", spec.resource, spec.action))
            .collect::<Vec<_>>()
            .join("\n")
    ));
    for spec in specs {
        out.push_str(&render_args(spec));
        out.push('\n');
        out.push_str(&render_function(spec));
        out.push('\n');
    }
    out
}

fn render_args(spec: &CommandSpec) -> String {
    let mut out = format!(
        "/// Arguments for `{resource} {action}`.\n#[derive(Debug, Default, uniffi::Record)]\npub struct {type} {{\n",
        resource = spec.resource,
        action = spec.action,
        type = type_name(&spec.resource, &spec.action),
    );
    for field in &spec.fields {
        out.push_str(&format!("    pub {}: {},\n", field.rust, field.rust_type()));
    }
    out.push_str("}\n");
    out
}

fn render_function(spec: &CommandSpec) -> String {
    let name = fn_name(&spec.resource, &spec.action);
    let args = type_name(&spec.resource, &spec.action);
    let param = if spec.fields.is_empty() {
        "_args"
    } else {
        "args"
    };
    let map_decl = if spec.fields.is_empty() {
        "let map"
    } else {
        "let mut map"
    };
    let mut out = format!(
        "/// {}\n#[uniffi::export]\npub fn {name}({param}: {args}) -> Result<{return_type}, ClankerdError> {{\n    let engine = open_engine()?;\n    {map_decl} = serde_json::Map::new();\n",
        spec.summary,
        return_type = spec.return_type,
    );
    for field in &spec.fields {
        out.push_str(&field.insertion());
        out.push('\n');
    }
    out.push_str(&format!(
        "    let command = parse_command(\"{resource}\", \"{action}\", &map).map_err(|message| ClankerdError::InvalidParameter {{ message }})?;\n",
        resource = spec.resource,
        action = spec.action,
    ));
    match (spec.resource.as_str(), spec.action.as_str()) {
        ("machine", "logs") => {
            out.push_str(
                "    let _ = command;\n    Ok(MachineLogsStream {\n        engine,\n        machine: args.machine.clone(),\n        state: Mutex::new(LogsState::Unloaded),\n    })\n}\n",
            );
        }
        ("machine", "exec") => {
            out.push_str(
                "    let Command::Machine(machine) = command else { unreachable!() };\n    let MachineCommand::Exec(exec_args) = *machine else { unreachable!() };\n    let machine = engine.get(&exec_args.machine).map_err(ClankerdError::from)?;\n    let exec = machine.exec_create(ExecConfig {\n        cmd: exec_args.cmd,\n        env: exec_args.env,\n        working_dir: exec_args.workdir.unwrap_or_else(|| INHERIT_WORKING_DIR.to_owned()),\n        user: exec_args.user.unwrap_or_default(),\n        tty: exec_args.tty,\n        attach_stdin: exec_args.interactive || exec_args.tty,\n        size: None,\n    }).map_err(ClankerdError::from)?;\n    let streams = exec.start().map_err(ClankerdError::from)?;\n    Ok(MachineExecStream::new(streams, exec))\n}\n",
            );
        }
        ("machine", "run") => {
            out.push_str(
                "    // Foreground runs cannot go through execute(): it returns\n    // \"requires a streaming caller\" for a non-detached Run, as it\n    // does for Exec. The CLI and MCP use the same direct\n    // create + start_attached path, so this is the shared one.\n    let Command::Machine(machine) = command else { unreachable!() };\n    match *machine {\n        MachineCommand::Run(run) if run.detach => match execute(&engine, Command::Machine(Box::new(MachineCommand::Run(run)))).map_err(ClankerdError::from)? {\n            clankerd_commands::CommandResult::Operations(operations) => Ok(MachineRunResult::Detached(operations)),\n            _ => unreachable!(),\n        },\n        MachineCommand::Run(run) => {\n            let machine = create(&engine, run.create).map_err(ClankerdError::from)?;\n            let streams = machine.start_attached(None).map_err(ClankerdError::from)?;\n            Ok(MachineRunResult::Foreground(Arc::new(MachineRunStream::new(machine, streams))))\n        }\n        _ => unreachable!(),\n    }\n}\n",
            );
        }
        _ => {
            out.push_str("    match execute(&engine, command).map_err(ClankerdError::from)? {\n");
            out.push_str(&inspect_or_plain_match(spec));
            out.push_str("    }\n}\n");
        }
    }
    out
}

fn inspect_or_plain_match(spec: &CommandSpec) -> String {
    match (spec.resource.as_str(), spec.action.as_str()) {
        ("machine", "inspect") => {
            "        clankerd_commands::CommandResult::MachineInspect(records, diagnostics) => {\n            if let Some(diagnostic) = diagnostics.into_iter().next() {\n                return Err(diagnostic_to_error(diagnostic));\n            }\n            Ok(records)\n        }\n        _ => unreachable!(),\n".to_owned()
        }
        ("network", "inspect") => {
            "        clankerd_commands::CommandResult::VirtualNetworkInspect(records, diagnostics) => {\n            if let Some(diagnostic) = diagnostics.into_iter().next() {\n                return Err(diagnostic_to_error(diagnostic));\n            }\n            Ok(records)\n        }\n        _ => unreachable!(),\n".to_owned()
        }
        ("volume", "inspect") => {
            "        clankerd_commands::CommandResult::VolumeInspect(records, diagnostics) => {\n            if let Some(diagnostic) = diagnostics.into_iter().next() {\n                return Err(diagnostic_to_error(diagnostic));\n            }\n            Ok(records)\n        }\n        _ => unreachable!(),\n".to_owned()
        }
        ("machine", "ls") => {
            "        clankerd_commands::CommandResult::Machines(records) => Ok(records),\n        _ => unreachable!(),\n".to_owned()
        }
        ("image", "ls") => {
            "        clankerd_commands::CommandResult::OciImages(records, _) => Ok(records),\n        _ => unreachable!(),\n".to_owned()
        }
        ("network", "ls") => {
            "        clankerd_commands::CommandResult::VirtualNetworks(records) => Ok(records),\n        _ => unreachable!(),\n".to_owned()
        }
        ("volume", "ls") => {
            "        clankerd_commands::CommandResult::Volumes(records) => Ok(records),\n        _ => unreachable!(),\n".to_owned()
        }
        ("image", "pull") => {
            "        clankerd_commands::CommandResult::OciImage(record) => Ok(record),\n        _ => unreachable!(),\n".to_owned()
        }
        _ => {
            // Every other canonical command is a mutation returning operations.
            debug_assert_eq!(spec.result_kind, "mutation");
            "        clankerd_commands::CommandResult::Operations(records) => Ok(records),\n        _ => unreachable!(),\n".to_owned()
        }
    }
}

const HEADER: &str = r#"//! @generated by `clankerd-ffi-gen` from `describe_contract()`.
//! Do not edit by hand. Regenerate with:
//! `mise exec -- cargo run --locked -p clankerd-ffi-gen`

use clankerd_commands::results::{
    MachineRecord, MachineSummaryRecord, OciImageRecord, Operation, VirtualNetworkRecord,
    VolumeRecord,
};
use clankerd_commands::{Command, EngineOptions, MachineCommand, create, execute, parse_command};
use libclankerd::{Engine, ErrorKind, ExecConfig, INHERIT_WORKING_DIR, MachineStatus};
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

uniffi::setup_scaffolding!();

/// Typed bridge error carrying the contract diagnostic kind and message.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum ClankerdError {
    NotFound { message: String },
    Conflict { message: String },
    InvalidParameter { message: String },
    Unavailable { message: String },
    System { message: String },
}

impl ClankerdError {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::NotFound { .. } => "NotFound",
            Self::Conflict { .. } => "Conflict",
            Self::InvalidParameter { .. } => "InvalidParameter",
            Self::Unavailable { .. } => "Unavailable",
            Self::System { .. } => "System",
        }
    }

    pub fn message(&self) -> &str {
        match self {
            Self::NotFound { message }
            | Self::Conflict { message }
            | Self::InvalidParameter { message }
            | Self::Unavailable { message }
            | Self::System { message } => message,
        }
    }
}

impl From<libclankerd::Error> for ClankerdError {
    fn from(error: libclankerd::Error) -> Self {
        let message = error.message().to_owned();
        match error.kind() {
            ErrorKind::NotFound => Self::NotFound { message },
            ErrorKind::Conflict => Self::Conflict { message },
            ErrorKind::InvalidParameter => Self::InvalidParameter { message },
            ErrorKind::Unavailable => Self::Unavailable { message },
            ErrorKind::System => Self::System { message },
        }
    }
}

impl std::fmt::Display for ClankerdError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.kind(), self.message())
    }
}

impl std::error::Error for ClankerdError {}

/// OCI image pull policy, as a contract `pull` argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PullPolicy {
    Missing,
    Always,
    Never,
}

impl PullPolicy {
    fn as_str(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Always => "always",
            Self::Never => "never",
        }
    }
}

/// Virtual network mode, as a contract `mode` argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum NetworkMode {
    Shared,
    HostOnly,
    Bridged,
}

impl NetworkMode {
    fn as_str(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::HostOnly => "host-only",
            Self::Bridged => "bridged",
        }
    }
}

/// Output collected from a stream command by `collect()`: stdout, stderr
/// (empty for commands without one) and the exit code (`None` for logs).
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct CollectedOutput {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub exit_code: Option<i32>,
}

fn open_engine() -> Result<Engine, ClankerdError> {
    Engine::new(EngineOptions::from_env().config(true)?).map_err(ClankerdError::from)
}

fn diagnostic_to_error(diagnostic: clankerd_commands::results::Diagnostic) -> ClankerdError {
    let message = diagnostic.message;
    match diagnostic.kind.as_str() {
        "NotFound" => ClankerdError::NotFound { message },
        "Conflict" => ClankerdError::Conflict { message },
        "InvalidParameter" => ClankerdError::InvalidParameter { message },
        "Unavailable" => ClankerdError::Unavailable { message },
        _ => ClankerdError::System { message },
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn read_chunk(reader: &mut impl Read) -> Option<Vec<u8>> {
    let mut buf = [0u8; 8192];
    match reader.read(&mut buf) {
        Ok(0) | Err(_) => None,
        Ok(n) => Some(buf[..n].to_vec()),
    }
}

enum Pumped {
    Stdout(Vec<u8>),
    Stderr(Vec<u8>),
    Exit(i32),
    Error(String),
}

/// One chunk of an exec or foreground-run stream.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum OutputChunk {
    Stdout(Vec<u8>),
    Stderr(Vec<u8>),
    Exit(i32),
}

/// Write side of an exec's stdin. Dropping it, or `close()`, is EOF.
#[derive(uniffi::Object)]
pub struct ExecStdinWriter {
    stdin: Mutex<Option<libclankerd::ExecStdin>>,
}

#[uniffi::export]
impl ExecStdinWriter {
    pub fn write(&self, data: Vec<u8>) -> Result<(), ClankerdError> {
        let mut stdin = self.stdin.lock().unwrap();
        let Some(stdin) = stdin.as_mut() else {
            return Err(ClankerdError::InvalidParameter {
                message: "stdin already closed".to_owned(),
            });
        };
        stdin
            .write_all(&data)
            .map_err(|error| ClankerdError::System {
                message: error.to_string(),
            })
    }

    pub fn close(&self) {
        let _ = self.stdin.lock().unwrap().take();
    }
}

/// Pumps an `ExecStreams` into one channel, alternating stdout and
/// stderr so neither starves, then reports the exit status. The stdin
/// writer is taken out first so the caller can feed it independently.
fn spawn_pump(
    mut streams: libclankerd::ExecStreams,
) -> (Receiver<Pumped>, Option<Arc<ExecStdinWriter>>) {
    let stdin = streams
        .stdin
        .take()
        .map(|stdin| Arc::new(ExecStdinWriter {
            stdin: Mutex::new(Some(stdin)),
        }));
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut stdout_done = false;
        let mut stderr_done = false;
        while !stdout_done || !stderr_done {
            if !stdout_done {
                match read_chunk(&mut streams.stdout) {
                    Some(chunk) => {
                        if tx.send(Pumped::Stdout(chunk)).is_err() {
                            return;
                        }
                    }
                    None => stdout_done = true,
                }
            }
            if !stderr_done {
                match read_chunk(&mut streams.stderr) {
                    Some(chunk) => {
                        if tx.send(Pumped::Stderr(chunk)).is_err() {
                            return;
                        }
                    }
                    None => stderr_done = true,
                }
            }
        }
        match streams.wait() {
            Ok(status) => {
                let _ = tx.send(Pumped::Exit(status.exit_code));
            }
            Err(error) => {
                let _ = tx.send(Pumped::Error(error.to_string()));
            }
        }
    });
    (rx, stdin)
}

fn drain_collect(rx: Receiver<Pumped>) -> Result<CollectedOutput, ClankerdError> {
    let mut out = CollectedOutput::default();
    while let Ok(pumped) = rx.recv() {
        match pumped {
            Pumped::Stdout(bytes) => out.stdout.extend(bytes),
            Pumped::Stderr(bytes) => out.stderr.extend(bytes),
            Pumped::Exit(code) => {
                out.exit_code = Some(code);
                return Ok(out);
            }
            Pumped::Error(message) => return Err(ClankerdError::System { message }),
        }
    }
    Ok(out)
}

fn close_stdin(writer: &Option<Arc<ExecStdinWriter>>) {
    if let Some(writer) = writer {
        writer.close();
    }
}

/// Stream returned by `machine logs`. `next()` returns chunks of the
/// console output, then `None` at end of file. The protocol loads the
/// whole console file (`MachineHandle::logs` is a `fs::read`), so
/// `next()` chunks the loaded bytes instead of re-reading per chunk.
#[derive(uniffi::Object)]
pub struct MachineLogsStream {
    engine: Engine,
    machine: String,
    state: Mutex<LogsState>,
}

enum LogsState {
    Unloaded,
    Loaded { data: Vec<u8>, pos: usize },
}

#[uniffi::export]
impl MachineLogsStream {
    pub fn collect(&self) -> Result<CollectedOutput, ClankerdError> {
        match execute(
            &self.engine,
            Command::Machine(Box::new(MachineCommand::Logs {
                machine: self.machine.clone(),
            })),
        )
        .map_err(ClankerdError::from)?
        {
            clankerd_commands::CommandResult::Logs(stdout) => Ok(CollectedOutput {
                stdout,
                stderr: Vec::new(),
                exit_code: None,
            }),
            _ => unreachable!(),
        }
    }

    pub async fn next(&self) -> Result<Option<Vec<u8>>, ClankerdError> {
        let mut state = self.state.lock().unwrap();
        if matches!(*state, LogsState::Unloaded) {
            let data = match execute(
                &self.engine,
                Command::Machine(Box::new(MachineCommand::Logs {
                    machine: self.machine.clone(),
                })),
            )
            .map_err(ClankerdError::from)?
            {
                clankerd_commands::CommandResult::Logs(bytes) => bytes,
                _ => unreachable!(),
            };
            *state = LogsState::Loaded { data, pos: 0 };
        }
        let LogsState::Loaded { data, pos } = &mut *state else {
            unreachable!()
        };
        if *pos >= data.len() {
            return Ok(None);
        }
        let end = (*pos + 8192).min(data.len());
        let chunk = data[*pos..end].to_vec();
        *pos = end;
        Ok(Some(chunk))
    }
}

/// Shared pump state for `machine exec` and foreground `machine run`:
/// both pump `ExecStreams` through the same channel and differ only in
/// what exit / drop do to the guest process / machine.
struct PumpedStream {
    rx: Mutex<Option<Receiver<Pumped>>>,
    stdin_writer: Option<Arc<ExecStdinWriter>>,
    finished: AtomicBool,
}

impl PumpedStream {
    fn new(streams: libclankerd::ExecStreams) -> Self {
        let (rx, stdin_writer) = spawn_pump(streams);
        Self {
            rx: Mutex::new(Some(rx)),
            stdin_writer,
            finished: AtomicBool::new(false),
        }
    }

    fn collect(&self) -> Result<CollectedOutput, ClankerdError> {
        let rx = self
            .rx
            .lock()
            .unwrap()
            .take()
            .ok_or_else(|| ClankerdError::InvalidParameter {
                message: "stream already collected".to_owned(),
            })?;
        close_stdin(&self.stdin_writer);
        let out = drain_collect(rx)?;
        self.finished.store(true, Ordering::Relaxed);
        Ok(out)
    }

    fn next_pumped(&self) -> Result<Option<Pumped>, ClankerdError> {
        let mut rx = self.rx.lock().unwrap();
        let Some(rx) = rx.as_mut() else {
            return Ok(None);
        };
        match rx.recv() {
            Ok(pumped) => Ok(Some(pumped)),
            Err(_) => {
                self.finished.store(true, Ordering::Relaxed);
                Ok(None)
            }
        }
    }

    fn stdin_writer(&self) -> Option<Arc<ExecStdinWriter>> {
        self.stdin_writer.clone()
    }

    fn is_finished(&self) -> bool {
        self.finished.load(Ordering::Relaxed)
    }

    fn mark_finished(&self) {
        self.finished.store(true, Ordering::Relaxed);
    }
}

/// Stream returned by `machine exec`. `next()` returns stdout/stderr
/// chunks, then an `Exit` chunk and then `None`. Dropping the stream
/// before exit kills the guest process.
#[derive(uniffi::Object)]
pub struct MachineExecStream {
    pumped: PumpedStream,
    exec: Option<libclankerd::Exec>,
}

impl MachineExecStream {
    fn new(streams: libclankerd::ExecStreams, exec: libclankerd::Exec) -> Self {
        Self {
            pumped: PumpedStream::new(streams),
            exec: Some(exec),
        }
    }
}

#[uniffi::export]
impl MachineExecStream {
    pub fn collect(&self) -> Result<CollectedOutput, ClankerdError> {
        self.pumped.collect()
    }

    pub async fn next(&self) -> Result<Option<OutputChunk>, ClankerdError> {
        match self.pumped.next_pumped()? {
            None => Ok(None),
            Some(Pumped::Stdout(bytes)) => Ok(Some(OutputChunk::Stdout(bytes))),
            Some(Pumped::Stderr(bytes)) => Ok(Some(OutputChunk::Stderr(bytes))),
            Some(Pumped::Exit(code)) => {
                self.pumped.mark_finished();
                Ok(Some(OutputChunk::Exit(code)))
            }
            Some(Pumped::Error(message)) => Err(ClankerdError::System { message }),
        }
    }

    pub fn stdin_writer(&self) -> Option<Arc<ExecStdinWriter>> {
        self.pumped.stdin_writer()
    }

    /// Stops the guest process now, as dropping the stream does.
    pub fn cancel(&self) {
        if let Some(exec) = &self.exec {
            let _ = exec.kill(libc::SIGKILL);
        }
    }
}

impl Drop for MachineExecStream {
    fn drop(&mut self) {
        if !self.pumped.is_finished()
            && let Some(exec) = &self.exec
        {
            let _ = exec.kill(libc::SIGKILL);
        }
    }
}

/// Stream returned by a foreground `machine run`. Like `machine exec`,
/// plus the machine is stopped and removed when the run exits (or the
/// stream is dropped first), as the CLI does.
#[derive(uniffi::Object)]
pub struct MachineRunStream {
    machine: libclankerd::MachineHandle,
    pumped: PumpedStream,
}

impl MachineRunStream {
    fn new(machine: libclankerd::MachineHandle, streams: libclankerd::ExecStreams) -> Self {
        Self {
            machine,
            pumped: PumpedStream::new(streams),
        }
    }

    fn finish_run(&self) -> Result<(), ClankerdError> {
        self.pumped.mark_finished();
        let _ = self.machine.stop(Duration::from_secs(10));
        self.machine.remove(true).map_err(ClankerdError::from)
    }
}

#[uniffi::export]
impl MachineRunStream {
    pub fn collect(&self) -> Result<CollectedOutput, ClankerdError> {
        let out = self.pumped.collect()?;
        self.finish_run()?;
        Ok(out)
    }

    pub async fn next(&self) -> Result<Option<OutputChunk>, ClankerdError> {
        match self.pumped.next_pumped()? {
            None => Ok(None),
            Some(Pumped::Stdout(bytes)) => Ok(Some(OutputChunk::Stdout(bytes))),
            Some(Pumped::Stderr(bytes)) => Ok(Some(OutputChunk::Stderr(bytes))),
            Some(Pumped::Exit(code)) => {
                self.finish_run()?;
                Ok(Some(OutputChunk::Exit(code)))
            }
            Some(Pumped::Error(message)) => Err(ClankerdError::System { message }),
        }
    }

    pub fn stdin_writer(&self) -> Option<Arc<ExecStdinWriter>> {
        self.pumped.stdin_writer()
    }

    /// Stops and removes the machine now, as dropping the stream does.
    pub fn cancel(&self) {
        if !self.pumped.is_finished() {
            let _ = self.machine.stop(Duration::from_secs(10));
            let _ = self.machine.remove(true);
        }
    }
}

impl Drop for MachineRunStream {
    fn drop(&mut self) {
        if !self.pumped.is_finished() {
            let _ = self.machine.stop(Duration::from_secs(10));
            let _ = self.machine.remove(true);
        }
    }
}

/// Result of `machine run`: detached runs return their operation;
/// foreground runs return a stream.
#[derive(uniffi::Enum)]
pub enum MachineRunResult {
    Detached(Vec<Operation>),
    Foreground(Arc<MachineRunStream>),
}

/// Hand-written, outside the contract: engine open. The same options
/// the CLI takes; omitted fields keep the environment value, then the
/// channel defaults from `EngineOptions::config`.
#[derive(Debug, Default, uniffi::Record)]
pub struct BridgeEngineOptions {
    pub state_dir: Option<String>,
    pub cache_dir: Option<String>,
    pub runtime_dir: Option<String>,
    pub insecure_registries: Option<Vec<String>>,
    pub internal_local_guestd: Option<String>,
    pub internal_vmspawn: Option<String>,
    pub internal_guest_management_environment_source: Option<String>,
}

/// A long-lived engine, for `refresh()` and the events stream.
#[derive(uniffi::Object)]
pub struct ClankerdEngine {
    engine: Engine,
}

#[uniffi::export]
pub fn engine_open(options: BridgeEngineOptions) -> Result<Arc<ClankerdEngine>, ClankerdError> {
    let mut opts = EngineOptions::from_env();
    if let Some(value) = options.state_dir {
        opts.common.state_dir = Some(PathBuf::from(value));
    }
    if let Some(value) = options.cache_dir {
        opts.cache_dir = Some(PathBuf::from(value));
    }
    if let Some(value) = options.runtime_dir {
        opts.runtime_dir = Some(PathBuf::from(value));
    }
    if let Some(value) = options.insecure_registries {
        opts.common.insecure_registries = value;
    }
    if let Some(value) = options.internal_local_guestd {
        opts.internal_local_guestd = Some(PathBuf::from(value));
    }
    if let Some(value) = options.internal_vmspawn {
        opts.internal_vmspawn = Some(PathBuf::from(value));
    }
    if let Some(value) = options.internal_guest_management_environment_source {
        opts.internal_guest_management_environment_source = Some(PathBuf::from(value));
    }
    let engine = Engine::new(opts.config(true)?).map_err(ClankerdError::from)?;
    Ok(Arc::new(ClankerdEngine { engine }))
}

#[uniffi::export]
impl ClankerdEngine {
    /// Re-reads the store and reconciles machines whose VMM process
    /// died, without starting new threads (see `Engine::refresh`).
    pub fn refresh(&self) -> Result<(), ClankerdError> {
        self.engine.refresh().map_err(ClankerdError::from)
    }

    pub fn machine_ls(&self, all: bool) -> Result<Vec<MachineSummaryRecord>, ClankerdError> {
        Ok(self
            .engine
            .list(all)
            .map_err(ClankerdError::from)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    pub fn events(&self) -> Result<Arc<EngineEventsStream>, ClankerdError> {
        let snapshot = self
            .engine
            .list(true)
            .map_err(ClankerdError::from)?
            .into_iter()
            .map(|summary| (summary.id.clone(), snapshot_of(&summary)))
            .collect();
        Ok(Arc::new(EngineEventsStream {
            engine: self.engine.clone(),
            state: Mutex::new(EventsState {
                snapshot,
                pending: VecDeque::new(),
            }),
        }))
    }
}

/// Hand-written, outside the contract: the channel's network helper.
/// The same five fields as `vmctl helper status --output json`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HelperStatus {
    pub installed: bool,
    pub running: bool,
    pub installed_version: Option<String>,
    pub version: String,
    pub matches: bool,
}

#[uniffi::export]
pub fn helper_status() -> Result<HelperStatus, ClankerdError> {
    let status = clankerd_commands::helper::status()?;
    Ok(HelperStatus {
        installed: status.installed,
        running: status.running,
        installed_version: status.installed_version,
        version: status.version,
        matches: status.matches,
    })
}

/// One machine state change, as seen by [`EngineEventsStream`].
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EngineEvent {
    pub action: String,
    pub machine_id: String,
    pub machine_name: String,
    pub exit_code: Option<i32>,
    pub time_ms: u64,
}

struct MachineSnapshot {
    name: String,
    status: MachineStatus,
    exit_code: Option<i32>,
}

struct EventsState {
    snapshot: HashMap<String, MachineSnapshot>,
    pending: VecDeque<EngineEvent>,
}

/// The engine's events. Polls `refresh()` and the machine list, so
/// changes made by other processes (CLI, MCP) appear within a poll
/// interval; events from this point on only. `Engine::events()` is
/// not used: it only emits changes made through this process's
/// engine, so external changes would be missed without a refresh
/// and list diff.
#[derive(uniffi::Object)]
pub struct EngineEventsStream {
    engine: Engine,
    state: Mutex<EventsState>,
}

fn snapshot_of(summary: &libclankerd::MachineSummary) -> MachineSnapshot {
    MachineSnapshot {
        name: summary.name.clone(),
        status: summary.state.status,
        exit_code: matches!(
            summary.state.status,
            MachineStatus::Exited | MachineStatus::Dead
        )
        .then_some(summary.state.exit_code),
    }
}

fn event_for(
    id: &str,
    name: &str,
    action: &str,
    exit_code: Option<i32>,
) -> EngineEvent {
    EngineEvent {
        action: action.to_owned(),
        machine_id: id.to_owned(),
        machine_name: name.to_owned(),
        exit_code,
        time_ms: now_ms(),
    }
}

fn exit_action(exit_code: Option<i32>) -> &'static str {
    if exit_code == Some(137) {
        "killed"
    } else {
        "exited"
    }
}

#[uniffi::export]
impl EngineEventsStream {
    pub async fn next(&self) -> Result<EngineEvent, ClankerdError> {
        loop {
            if let Some(event) = self.state.lock().unwrap().pending.pop_front() {
                return Ok(event);
            }
            self.engine.refresh().map_err(ClankerdError::from)?;
            let listed = self.engine.list(true).map_err(ClankerdError::from)?;
            {
                let mut state = self.state.lock().unwrap();
                for summary in &listed {
                    let current = snapshot_of(summary);
                    match state.snapshot.get(&summary.id) {
                        None => {
                            let action = match current.status {
                                MachineStatus::Running => Some("started"),
                                MachineStatus::Created => Some("created"),
                                MachineStatus::Exited | MachineStatus::Dead => {
                                    Some(exit_action(current.exit_code))
                                }
                            };
                            if let Some(action) = action {
                                state.pending.push_back(event_for(
                                    &summary.id,
                                    &summary.name,
                                    action,
                                    current.exit_code,
                                ));
                            }
                        }
                        Some(previous)
                            if previous.status != current.status
                                && current.status == MachineStatus::Running =>
                        {
                            state.pending.push_back(event_for(
                                &summary.id,
                                &summary.name,
                                "started",
                                None,
                            ));
                        }
                        Some(previous)
                            if previous.status == MachineStatus::Running
                                && current.status != MachineStatus::Running =>
                        {
                            state.pending.push_back(event_for(
                                &summary.id,
                                &summary.name,
                                exit_action(current.exit_code),
                                current.exit_code,
                            ));
                        }
                        _ => {}
                    }
                    state.snapshot.insert(summary.id.clone(), current);
                }
                let mut gone: Vec<String> = state
                    .snapshot
                    .keys()
                    .filter(|id| !listed.iter().any(|summary| &summary.id == *id))
                    .cloned()
                    .collect();
                gone.sort();
                for id in gone {
                    if let Some(previous) = state.snapshot.remove(&id) {
                        state.pending.push_back(EngineEvent {
                            action: "removed".to_owned(),
                            machine_id: id,
                            machine_name: previous.name,
                            exit_code: None,
                            time_ms: now_ms(),
                        });
                    }
                }
            }
            if let Some(event) = self.state.lock().unwrap().pending.pop_front() {
                return Ok(event);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

"#;

#[cfg(test)]
mod tests {
    use super::generate;

    #[test]
    fn generate_is_deterministic_and_covers_every_contract_command() {
        let first = generate().expect("generate bridge");
        assert_eq!(
            first,
            generate().expect("generate again"),
            "output must be byte-identical"
        );
        for (resource, action) in [
            ("machine", "run"),
            ("machine", "create"),
            ("machine", "start"),
            ("machine", "update"),
            ("machine", "reimage"),
            ("machine", "stop"),
            ("machine", "kill"),
            ("machine", "ls"),
            ("machine", "inspect"),
            ("machine", "logs"),
            ("machine", "exec"),
            ("machine", "rm"),
            ("image", "pull"),
            ("image", "ls"),
            ("image", "rm"),
            ("network", "ls"),
            ("network", "create"),
            ("network", "inspect"),
            ("network", "rm"),
            ("volume", "ls"),
            ("volume", "create"),
            ("volume", "inspect"),
            ("volume", "rm"),
        ] {
            assert!(
                first.contains(&format!("pub fn {resource}_{action}(")),
                "missing function {resource} {action}"
            );
            let pascal = |text: &str| {
                let mut chars = text.chars();
                match chars.next() {
                    Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
                    None => String::new(),
                }
            };
            assert!(
                first.contains(&format!(
                    "pub struct {}{}Args",
                    pascal(resource),
                    pascal(action)
                )),
                "missing args record for {resource} {action}"
            );
        }
        assert!(first.contains("pub struct CollectedOutput"));
        assert!(first.contains("pub fn collect"));
        assert!(first.contains("ClankerdError"));
        assert!(
            !first.contains("pub fn run("),
            "shortcuts must not be generated"
        );
        assert!(!first.contains("pub fn ps("));
    }
}
