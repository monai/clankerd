//! Codemod generating the `clankerd-ffi` crate from the contract.
//!
//! One exported `ClankerdEngine` method per canonical `(resource, action)`
//! pair in [`clankerd_commands::describe_contract`] (shortcuts excluded),
//! one typed argument record per command, typed results reused from the
//! commands crate, and the typed [`ClankerdError`] (see generated code).
//! Every method converts its record into a JSON argument map and runs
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
            Ok(inspect_type(record))
        }
        "mutation" => {
            check(Some("operation"), "Operation", OPERATION_FIELDS)?;
            Ok("Vec<Operation>".to_owned())
        }
        "image" => {
            check(Some("image"), "ImageRecord", IMAGE_FIELDS)?;
            Ok("OciImageRecord".to_owned())
        }
        "status" => {
            check(
                Some("helper_status"),
                "HelperStatusRecord",
                &[
                    "installed",
                    "installed_version",
                    "matches",
                    "running",
                    "version",
                ],
            )?;
            Ok("HelperStatusRecord".to_owned())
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

/// The result of an inspect command: its records and per-item diagnostics.
fn inspect_type(record: &str) -> String {
    format!("{}Inspection", record.trim_end_matches("Record"))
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
        "pub const GENERATED_COMMANDS: &[(&str, &str, &[&str])] = &[\n{}\n];\n\n",
        specs
            .iter()
            .map(|spec| format!(
                "    (\"{}\", \"{}\", &[{}]),",
                spec.resource,
                spec.action,
                spec.fields
                    .iter()
                    .map(|field| format!("\"{}\"", field.rust))
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
            .collect::<Vec<_>>()
            .join("\n")
    ));
    for record in ["MachineRecord", "VirtualNetworkRecord", "VolumeRecord"] {
        out.push_str(&format!(
            "/// The records found and one diagnostic per reference that failed.\n#[derive(Debug, uniffi::Record)]\npub struct {} {{\n    pub records: Vec<{record}>,\n    pub diagnostics: Vec<Diagnostic>,\n}}\n\n",
            inspect_type(record)
        ));
    }
    for spec in specs {
        out.push_str(&render_args(spec));
        out.push('\n');
    }
    out.push_str("#[uniffi::export]\nimpl ClankerdEngine {\n");
    for spec in specs {
        out.push_str(&render_method(spec));
        out.push('\n');
    }
    out.push_str("}\n");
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

fn render_method(spec: &CommandSpec) -> String {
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
        "/// {}\npub fn {name}(&self, {param}: {args}) -> Result<{return_type}, ClankerdError> {{\n    {map_decl} = serde_json::Map::new();\n",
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
                "    let _ = command;\n    Ok(MachineLogsStream {\n        engine: self.engine.clone(),\n        machine: args.machine.clone(),\n        state: Mutex::new(LogsState::Unloaded),\n    })\n}\n",
            );
        }
        ("machine", "exec") => {
            out.push_str(
                "    let Command::Machine(machine) = command else { unreachable!() };\n    let MachineCommand::Exec(exec_args) = *machine else { unreachable!() };\n    let machine = self.engine.get(&exec_args.machine).map_err(ClankerdError::from)?;\n    let exec = machine.exec_create(ExecConfig {\n        cmd: exec_args.cmd,\n        env: exec_args.env,\n        working_dir: exec_args.workdir.unwrap_or_else(|| INHERIT_WORKING_DIR.to_owned()),\n        user: exec_args.user.unwrap_or_default(),\n        tty: exec_args.tty,\n        attach_stdin: exec_args.interactive || exec_args.tty,\n        size: None,\n    }).map_err(ClankerdError::from)?;\n    let streams = exec.start().map_err(ClankerdError::from)?;\n    Ok(MachineExecStream::new(streams, exec))\n}\n",
            );
        }
        ("machine", "run") => {
            out.push_str(
                "    // Foreground runs cannot go through execute(): it returns\n    // \"requires a streaming caller\" for a non-detached Run, as it\n    // does for Exec. The CLI and MCP use the same direct\n    // create + start_attached path, so this is the shared one.\n    let Command::Machine(machine) = command else { unreachable!() };\n    match *machine {\n        MachineCommand::Run(run) if run.detach => match execute(|| Ok(self.engine.clone()), Command::Machine(Box::new(MachineCommand::Run(run)))).map_err(ClankerdError::from)? {\n            clankerd_commands::CommandResult::Operations(operations) => Ok(MachineRunResult::Detached(operations)),\n            _ => unreachable!(),\n        },\n        MachineCommand::Run(run) => {\n            let machine = create(&self.engine, run.create).map_err(ClankerdError::from)?;\n            let streams = machine.start_attached(None).map_err(|error| {\n                // The start error is the one to report, as in the CLI.\n                let _ = finish_foreground(&machine);\n                ClankerdError::from(error)\n            })?;\n            Ok(MachineRunResult::Foreground(Arc::new(MachineRunStream::new(machine, streams))))\n        }\n        _ => unreachable!(),\n    }\n}\n",
            );
        }
        _ => {
            out.push_str("    match execute(|| Ok(self.engine.clone()), command).map_err(ClankerdError::from)? {\n");
            out.push_str(&inspect_or_plain_match(spec));
            out.push_str("    }\n}\n");
        }
    }
    out
}

fn inspect_or_plain_match(spec: &CommandSpec) -> String {
    match (spec.resource.as_str(), spec.action.as_str()) {
        ("machine", "inspect") => inspect_arm("MachineInspect", &spec.return_type),
        ("network", "inspect") => inspect_arm("VirtualNetworkInspect", &spec.return_type),
        ("volume", "inspect") => inspect_arm("VolumeInspect", &spec.return_type),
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
        ("helper", "status") => {
            "        clankerd_commands::CommandResult::HelperStatus(record) => Ok(record),\n        _ => unreachable!(),\n".to_owned()
        }
        _ => {
            // Every other canonical command is a mutation returning operations.
            debug_assert_eq!(spec.result_kind, "mutation");
            "        clankerd_commands::CommandResult::Operations(records) => Ok(records),\n        _ => unreachable!(),\n".to_owned()
        }
    }
}

/// Throws only when nothing was found; otherwise returns records and
/// diagnostics together, as the CLI and MCP do.
fn inspect_arm(variant: &str, return_type: &str) -> String {
    format!(
        "        clankerd_commands::CommandResult::{variant}(records, mut diagnostics) => {{\n            if records.is_empty() && !diagnostics.is_empty() {{\n                return Err(diagnostic_to_error(diagnostics.remove(0)));\n            }}\n            Ok({return_type} {{ records, diagnostics }})\n        }}\n        _ => unreachable!(),\n"
    )
}

const HEADER: &str = r#"//! @generated by `clankerd-ffi-gen` from `describe_contract()`.
//! Do not edit by hand. Regenerate with:
//! `mise exec -- cargo run --locked -p clankerd-ffi-gen`

use clankerd_commands::results::{
    Diagnostic, HelperStatusRecord, MachineRecord, MachineSummaryRecord, OciImageRecord, Operation,
    VirtualNetworkRecord, VolumeRecord,
};
use clankerd_commands::{
    Command, EngineOptions, MachineCommand, create, execute, finish_foreground, parse_command,
};
use libclankerd::{Engine, ErrorKind, ExecConfig, INHERIT_WORKING_DIR, MachineStatus};
use std::collections::HashMap;
use std::future::{Future, poll_fn};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex, Once};
use std::task::{Context, Poll, Wake, Waker};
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

fn diagnostic_to_error(diagnostic: Diagnostic) -> ClankerdError {
    let message = diagnostic.message;
    match diagnostic.kind.as_str() {
        "NotFound" => ClankerdError::NotFound { message },
        "Conflict" => ClankerdError::Conflict { message },
        "InvalidParameter" => ClankerdError::InvalidParameter { message },
        "Unavailable" => ClankerdError::Unavailable { message },
        _ => ClankerdError::System { message },
    }
}

fn unix_ms(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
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

/// Items a stream's producer thread may run ahead of `next()`.
const STREAM_CAPACITY: usize = 8;

/// The tasks waiting in `next()`.
#[derive(Default)]
struct Wakers(Mutex<Vec<Waker>>);

impl Wakers {
    fn register(&self, waker: &Waker) {
        self.0.lock().unwrap().push(waker.clone());
    }

    fn wake(&self) {
        for waker in std::mem::take(&mut *self.0.lock().unwrap()) {
            waker.wake();
        }
    }
}

/// The writing end of a stream's channel.
struct Producer<T> {
    tx: Option<SyncSender<T>>,
    wakers: Arc<Wakers>,
}

impl<T> Producer<T> {
    /// Blocks while the channel is full; `false` once the stream is gone.
    fn send(&self, item: T) -> bool {
        let sent = self.tx.as_ref().is_some_and(|tx| tx.send(item).is_ok());
        self.wakers.wake();
        sent
    }
}

impl<T> Clone for Producer<T> {
    fn clone(&self) -> Self {
        Self {
            tx: self.tx.clone(),
            wakers: self.wakers.clone(),
        }
    }
}

impl<T> Drop for Producer<T> {
    fn drop(&mut self) {
        // Disconnect before waking, so `next()` sees the end.
        self.tx = None;
        self.wakers.wake();
    }
}

/// The reading end of a stream's channel. `cancel()` drops the receiver,
/// which releases a blocked producer and ends a pending `next()`.
struct Consumer<T> {
    rx: Mutex<Option<Receiver<T>>>,
    wakers: Arc<Wakers>,
}

impl<T> Consumer<T> {
    fn poll(&self, context: &mut Context<'_>) -> Poll<Option<T>> {
        // Register first: a send after `try_recv` then still wakes us.
        self.wakers.register(context.waker());
        match self.rx.lock().unwrap().as_ref().map(Receiver::try_recv) {
            Some(Ok(item)) => Poll::Ready(Some(item)),
            Some(Err(TryRecvError::Empty)) => Poll::Pending,
            Some(Err(TryRecvError::Disconnected)) | None => Poll::Ready(None),
        }
    }

    async fn next(&self) -> Option<T> {
        poll_fn(|context| self.poll(context)).await
    }

    fn cancel(&self) {
        let receiver = self.rx.lock().unwrap().take();
        drop(receiver);
        self.wakers.wake();
    }
}

fn stream_channel<T>() -> (Producer<T>, Consumer<T>) {
    let (tx, rx) = mpsc::sync_channel(STREAM_CAPACITY);
    let wakers = Arc::new(Wakers::default());
    (
        Producer {
            tx: Some(tx),
            wakers: wakers.clone(),
        },
        Consumer {
            rx: Mutex::new(Some(rx)),
            wakers,
        },
    )
}

struct ThreadWaker(std::thread::Thread);

impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

/// Drives a `next()` to completion for the blocking `collect()`.
fn block_on<F: Future>(future: F) -> F::Output {
    let waker = Waker::from(Arc::new(ThreadWaker(std::thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
        std::thread::park();
    }
}

fn forward(
    reader: &mut libclankerd::ExecOutput,
    producer: &Producer<Pumped>,
    item: fn(Vec<u8>) -> Pumped,
) {
    while let Some(chunk) = read_chunk(reader) {
        if !producer.send(item(chunk)) {
            return;
        }
    }
}

/// Reads stdout and stderr each on its own thread into one channel, then
/// calls `on_exit` and reports the exit status. The stdin writer is taken
/// out first so the caller can feed it independently.
fn spawn_pump(
    mut streams: libclankerd::ExecStreams,
    on_exit: impl FnOnce() + Send + 'static,
) -> (Consumer<Pumped>, Option<Arc<ExecStdinWriter>>) {
    let stdin = streams.stdin.take().map(|stdin| {
        Arc::new(ExecStdinWriter {
            stdin: Mutex::new(Some(stdin)),
        })
    });
    let (producer, consumer) = stream_channel();
    std::thread::spawn(move || {
        let mut stderr = std::mem::replace(&mut streams.stderr, libclankerd::ExecOutput::empty());
        let stderr_producer = producer.clone();
        let stderr_reader = std::thread::spawn(move || {
            forward(&mut stderr, &stderr_producer, Pumped::Stderr);
        });
        forward(&mut streams.stdout, &producer, Pumped::Stdout);
        stderr_reader.join().expect("stderr reader");
        let status = streams.wait();
        on_exit();
        producer.send(match status {
            Ok(status) => Pumped::Exit(status.exit_code),
            Err(error) => Pumped::Error(error.to_string()),
        });
    });
    (consumer, stdin)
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
            || Ok(self.engine.clone()),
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
                || Ok(self.engine.clone()),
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

    /// Ends the stream and frees the loaded output.
    pub fn cancel(&self) {
        *self.state.lock().unwrap() = LogsState::Loaded {
            data: Vec::new(),
            pos: 0,
        };
    }
}

/// Shared pump state for `machine exec` and foreground `machine run`:
/// both pump `ExecStreams` through the same channel and differ only in
/// what exit, cancel and drop do to the guest process / machine.
struct PumpedStream {
    consumer: Consumer<Pumped>,
    stdin_writer: Option<Arc<ExecStdinWriter>>,
    collected: AtomicBool,
}

impl PumpedStream {
    fn new(streams: libclankerd::ExecStreams, on_exit: impl FnOnce() + Send + 'static) -> Self {
        let (consumer, stdin_writer) = spawn_pump(streams, on_exit);
        Self {
            consumer,
            stdin_writer,
            collected: AtomicBool::new(false),
        }
    }

    fn collect(&self) -> Result<CollectedOutput, ClankerdError> {
        if self.collected.swap(true, Ordering::Relaxed) {
            return Err(ClankerdError::InvalidParameter {
                message: "stream already collected".to_owned(),
            });
        }
        close_stdin(&self.stdin_writer);
        let mut out = CollectedOutput::default();
        while let Some(pumped) = block_on(self.consumer.next()) {
            match pumped {
                Pumped::Stdout(bytes) => out.stdout.extend(bytes),
                Pumped::Stderr(bytes) => out.stderr.extend(bytes),
                Pumped::Exit(code) => {
                    out.exit_code = Some(code);
                    break;
                }
                Pumped::Error(message) => return Err(ClankerdError::System { message }),
            }
        }
        Ok(out)
    }

    async fn next(&self) -> Result<Option<OutputChunk>, ClankerdError> {
        match self.consumer.next().await {
            None => Ok(None),
            Some(Pumped::Stdout(bytes)) => Ok(Some(OutputChunk::Stdout(bytes))),
            Some(Pumped::Stderr(bytes)) => Ok(Some(OutputChunk::Stderr(bytes))),
            Some(Pumped::Exit(code)) => Ok(Some(OutputChunk::Exit(code))),
            Some(Pumped::Error(message)) => Err(ClankerdError::System { message }),
        }
    }

    fn stdin_writer(&self) -> Option<Arc<ExecStdinWriter>> {
        self.stdin_writer.clone()
    }
}

/// Stream returned by `machine exec`. `next()` returns stdout/stderr
/// chunks, then an `Exit` chunk and then `None`. Dropping the stream
/// before exit kills the guest process.
#[derive(uniffi::Object)]
pub struct MachineExecStream {
    pumped: PumpedStream,
    exec: libclankerd::Exec,
    finished: Arc<AtomicBool>,
}

impl MachineExecStream {
    fn new(streams: libclankerd::ExecStreams, exec: libclankerd::Exec) -> Self {
        let finished = Arc::new(AtomicBool::new(false));
        let exited = finished.clone();
        Self {
            pumped: PumpedStream::new(streams, move || exited.store(true, Ordering::Relaxed)),
            exec,
            finished,
        }
    }
}

#[uniffi::export]
impl MachineExecStream {
    pub fn collect(&self) -> Result<CollectedOutput, ClankerdError> {
        self.pumped.collect()
    }

    pub async fn next(&self) -> Result<Option<OutputChunk>, ClankerdError> {
        self.pumped.next().await
    }

    pub fn stdin_writer(&self) -> Option<Arc<ExecStdinWriter>> {
        self.pumped.stdin_writer()
    }

    /// Ends the stream and kills the guest process, as dropping it does.
    pub fn cancel(&self) {
        self.pumped.consumer.cancel();
        let _ = self.exec.kill(libc::SIGKILL);
        close_stdin(&self.pumped.stdin_writer);
    }
}

impl Drop for MachineExecStream {
    fn drop(&mut self) {
        if !self.finished.load(Ordering::Relaxed) {
            let _ = self.exec.kill(libc::SIGKILL);
        }
    }
}

/// Stops and removes a foreground run's machine, once.
struct RunCleanup {
    machine: libclankerd::MachineHandle,
    once: Once,
}

impl RunCleanup {
    /// A failure is reported on stderr, as the CLI does.
    fn run(&self) {
        self.once.call_once(|| {
            if let Err(error) = finish_foreground(&self.machine) {
                let _ = writeln!(
                    std::io::stderr(),
                    "Error: {}: cleanup: {error}",
                    self.machine.id()
                );
            }
        });
    }
}

/// Stream returned by a foreground `machine run`. Like `machine exec`,
/// plus the machine is stopped and removed when the run exits (or the
/// stream is cancelled or dropped first), as the CLI does.
#[derive(uniffi::Object)]
pub struct MachineRunStream {
    pumped: PumpedStream,
    cleanup: Arc<RunCleanup>,
}

impl MachineRunStream {
    fn new(machine: libclankerd::MachineHandle, streams: libclankerd::ExecStreams) -> Self {
        let cleanup = Arc::new(RunCleanup {
            machine,
            once: Once::new(),
        });
        let on_exit = cleanup.clone();
        Self {
            pumped: PumpedStream::new(streams, move || on_exit.run()),
            cleanup,
        }
    }
}

#[uniffi::export]
impl MachineRunStream {
    pub fn collect(&self) -> Result<CollectedOutput, ClankerdError> {
        self.pumped.collect()
    }

    pub async fn next(&self) -> Result<Option<OutputChunk>, ClankerdError> {
        self.pumped.next().await
    }

    pub fn stdin_writer(&self) -> Option<Arc<ExecStdinWriter>> {
        self.pumped.stdin_writer()
    }

    /// Ends the stream, then stops and removes the machine, as dropping
    /// it does.
    pub fn cancel(&self) {
        self.pumped.consumer.cancel();
        self.cleanup.run();
        close_stdin(&self.pumped.stdin_writer);
    }
}

impl Drop for MachineRunStream {
    fn drop(&mut self) {
        self.pumped.consumer.cancel();
        self.cleanup.run();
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

/// One open engine; every contract command is a method on it.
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

    pub fn events(&self) -> Result<Arc<EngineEventsStream>, ClankerdError> {
        let snapshot = self
            .engine
            .list(true)
            .map_err(ClankerdError::from)?
            .iter()
            .map(|summary| (summary.id.clone(), snapshot_of(summary)))
            .collect();
        let (producer, consumer) = stream_channel();
        let (stop, stopped) = mpsc::sync_channel(0);
        let engine = self.engine.clone();
        std::thread::spawn(move || poll_events(engine, snapshot, producer, stopped));
        Ok(Arc::new(EngineEventsStream {
            consumer,
            stop: Mutex::new(Some(stop)),
        }))
    }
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
    started_at: Option<SystemTime>,
    finished_at: Option<SystemTime>,
}

fn snapshot_of(summary: &libclankerd::MachineSummary) -> MachineSnapshot {
    MachineSnapshot {
        name: summary.name.clone(),
        started_at: summary.state.started_at,
        finished_at: summary.state.finished_at,
    }
}

fn event(
    id: &str,
    name: &str,
    action: &str,
    exit_code: Option<i32>,
    time: SystemTime,
) -> EngineEvent {
    EngineEvent {
        action: action.to_owned(),
        machine_id: id.to_owned(),
        machine_name: name.to_owned(),
        exit_code,
        time_ms: unix_ms(time),
    }
}

/// The changes since `snapshot`, oldest first, from what the store holds
/// now: a machine's latest start and exit, not the ones before them.
fn changes(
    engine: &Engine,
    snapshot: &mut HashMap<String, MachineSnapshot>,
) -> Result<Vec<EngineEvent>, ClankerdError> {
    engine.refresh().map_err(ClankerdError::from)?;
    let listed = engine.list(true).map_err(ClankerdError::from)?;
    let mut events = Vec::new();
    let mut current = HashMap::new();
    for summary in &listed {
        let (id, name) = (&summary.id, &summary.name);
        let previous = snapshot.remove(id);
        if previous.is_none() {
            events.push(event(id, name, "created", None, summary.created));
        }
        if let Some(time) = summary.state.started_at
            && previous.as_ref().and_then(|p| p.started_at) != Some(time)
        {
            events.push(event(id, name, "started", None, time));
        }
        if let Some(time) = summary.state.finished_at
            && summary.state.status != MachineStatus::Running
            && previous.as_ref().and_then(|p| p.finished_at) != Some(time)
        {
            let code = Some(summary.state.exit_code);
            events.push(event(id, name, "exited", code, time));
        }
        current.insert(id.clone(), snapshot_of(summary));
    }
    // What is left in the old snapshot is gone from the store.
    for (id, previous) in snapshot.drain() {
        let now = SystemTime::now();
        events.push(event(&id, &previous.name, "removed", None, now));
    }
    events.sort_by_key(|event| event.time_ms);
    *snapshot = current;
    Ok(events)
}

/// Polls until the stream is cancelled or dropped.
fn poll_events(
    engine: Engine,
    mut snapshot: HashMap<String, MachineSnapshot>,
    producer: Producer<Result<EngineEvent, ClankerdError>>,
    stopped: Receiver<()>,
) {
    loop {
        let items = match changes(&engine, &mut snapshot) {
            Ok(events) => events.into_iter().map(Ok).collect(),
            Err(error) => vec![Err(error)],
        };
        for item in items {
            if !producer.send(item) {
                return;
            }
        }
        if stopped.recv_timeout(Duration::from_millis(100)) == Err(RecvTimeoutError::Disconnected) {
            return;
        }
    }
}

/// The engine's events. A thread polls `refresh()` and the machine list,
/// so changes made by other processes (CLI, MCP) appear within a poll
/// interval; events from this point on only. `Engine::events()` is
/// not used: it only emits changes made through this process's
/// engine, so external changes would be missed without a refresh
/// and list diff.
#[derive(uniffi::Object)]
pub struct EngineEventsStream {
    consumer: Consumer<Result<EngineEvent, ClankerdError>>,
    /// Dropping it stops the poll thread.
    stop: Mutex<Option<SyncSender<()>>>,
}

#[uniffi::export]
impl EngineEventsStream {
    /// The next event, or `None` after `cancel()`.
    pub async fn next(&self) -> Result<Option<EngineEvent>, ClankerdError> {
        self.consumer.next().await.transpose()
    }

    /// Ends the stream and stops its poll thread.
    pub fn cancel(&self) {
        self.consumer.cancel();
        self.stop.lock().unwrap().take();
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
