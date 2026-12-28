//! Codemod generating the `clankerd-ffi` crate from the contract.
//!
//! One exported function per canonical `(resource, action)` pair in
//! [`clankerd_commands::describe_contract`] (shortcuts excluded), one
//! typed argument record per command, typed results reused from the
//! commands crate, and the typed [`ClankerdError`] (see generated code).
//! Every function converts its record into a JSON argument map and runs
//! the same `parse_command` + `execute` path the CLI and MCP use, so a
//! contract change (a renamed flag, a new argument, a new result kind)
//! makes generation fail until this file is extended. Stream commands
//! (`machine logs`, `machine exec`, foreground `machine run`) return
//! stream objects whose only method is `collect()`; ticket 15 adds
//! `async next()` and stdin. Output is deterministic: contract order,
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
            specs.push(spec(resource_name, action)?);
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

fn spec(resource: &str, action: &Value) -> Result<CommandSpec, String> {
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
) -> Result<String, String> {
    let expected = |want: Option<&str>| {
        if schema != want {
            return Err(format!(
                "contract: {resource} {action} result kind {kind} has schema {schema:?}, expected {want:?}; extend clankerd-ffi-gen"
            ));
        }
        Ok(())
    };
    match kind {
        "list" => {
            let record = match (resource, schema) {
                ("machine", Some("machine_summary")) => "MachineSummaryRecord",
                ("image", Some("image")) => "OciImageRecord",
                ("network", Some("network")) => "VirtualNetworkRecord",
                ("volume", Some("volume")) => "VolumeRecord",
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
                ("machine", Some("machine")) => "MachineRecord",
                ("network", Some("network")) => "VirtualNetworkRecord",
                ("volume", Some("volume")) => "VolumeRecord",
                _ => {
                    return Err(format!(
                        "contract: {resource} {action} inspect result schema {schema:?} is not a known inspect record"
                    ));
                }
            };
            Ok(format!("Vec<{record}>"))
        }
        "mutation" => {
            expected(Some("operation"))?;
            Ok("Vec<Operation>".to_owned())
        }
        "image" => {
            expected(Some("image"))?;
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
            expected(Some("operation"))?;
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
                "    let _ = command;\n    Ok(MachineLogsStream {\n        engine,\n        machine: args.machine.clone(),\n    })\n}\n",
            );
        }
        ("machine", "exec") => {
            out.push_str(
                "    let Command::Machine(machine) = command else { unreachable!() };\n    let MachineCommand::Exec(exec_args) = *machine else { unreachable!() };\n    let machine = engine.get(&exec_args.machine).map_err(ClankerdError::from)?;\n    let exec = machine.exec_create(ExecConfig {\n        cmd: exec_args.cmd,\n        env: exec_args.env,\n        working_dir: exec_args.workdir.unwrap_or_else(|| INHERIT_WORKING_DIR.to_owned()),\n        user: exec_args.user.unwrap_or_default(),\n        tty: exec_args.tty,\n        attach_stdin: exec_args.interactive || exec_args.tty,\n        size: None,\n    }).map_err(ClankerdError::from)?;\n    let streams = exec.start().map_err(ClankerdError::from)?;\n    Ok(MachineExecStream {\n        streams: Mutex::new(Some(streams)),\n    })\n}\n",
            );
        }
        ("machine", "run") => {
            out.push_str(
                "    let Command::Machine(machine) = command else { unreachable!() };\n    match *machine {\n        MachineCommand::Run(run) if run.detach => match execute(&engine, Command::Machine(Box::new(MachineCommand::Run(run)))).map_err(ClankerdError::from)? {\n            clankerd_commands::CommandResult::Operations(operations) => Ok(MachineRunResult::Detached(operations)),\n            _ => unreachable!(),\n        },\n        MachineCommand::Run(run) => {\n            let machine = create(&engine, run.create).map_err(ClankerdError::from)?;\n            let streams = machine.start_attached(None).map_err(ClankerdError::from)?;\n            Ok(MachineRunResult::Foreground(std::sync::Arc::new(MachineRunStream {\n                machine,\n                streams: Mutex::new(Some(streams)),\n            })))\n        }\n        _ => unreachable!(),\n    }\n}\n",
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
use libclankerd::{Engine, ErrorKind, ExecConfig, INHERIT_WORKING_DIR};
use std::io::Read;
use std::sync::Mutex;
use std::time::Duration;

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
    Engine::new(EngineOptions::from_env().config(true)).map_err(ClankerdError::from)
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

fn read_all(reader: &mut impl Read) -> Result<Vec<u8>, ClankerdError> {
    let mut bytes = Vec::new();
    reader
        .read_to_end(&mut bytes)
        .map_err(|error| ClankerdError::System {
            message: error.to_string(),
        })?;
    Ok(bytes)
}

/// Stream returned by `machine logs`; `collect()` is its only method.
/// Ticket 15 adds `async next()`.
#[derive(uniffi::Object)]
pub struct MachineLogsStream {
    engine: Engine,
    machine: String,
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
}

/// Stream returned by `machine exec`; `collect()` is its only method.
/// Ticket 15 adds `async next()` and stdin.
#[derive(uniffi::Object)]
pub struct MachineExecStream {
    streams: Mutex<Option<libclankerd::ExecStreams>>,
}

#[uniffi::export]
impl MachineExecStream {
    pub fn collect(&self) -> Result<CollectedOutput, ClankerdError> {
        let mut streams = self
            .streams
            .lock()
            .unwrap()
            .take()
            .ok_or_else(|| ClankerdError::InvalidParameter {
                message: "stream already collected".to_owned(),
            })?;
        drop(streams.stdin.take());
        let stdout = read_all(&mut streams.stdout)?;
        let stderr = read_all(&mut streams.stderr)?;
        let status = streams.wait().map_err(ClankerdError::from)?;
        Ok(CollectedOutput {
            stdout,
            stderr,
            exit_code: Some(status.exit_code),
        })
    }
}

/// Stream returned by a foreground `machine run`; `collect()` is its only
/// method and removes the machine, as the CLI does. Ticket 15 adds
/// `async next()` and stdin.
#[derive(uniffi::Object)]
pub struct MachineRunStream {
    machine: libclankerd::MachineHandle,
    streams: Mutex<Option<libclankerd::ExecStreams>>,
}

#[uniffi::export]
impl MachineRunStream {
    pub fn collect(&self) -> Result<CollectedOutput, ClankerdError> {
        let mut streams = self
            .streams
            .lock()
            .unwrap()
            .take()
            .ok_or_else(|| ClankerdError::InvalidParameter {
                message: "stream already collected".to_owned(),
            })?;
        drop(streams.stdin.take());
        let stdout = read_all(&mut streams.stdout)?;
        let stderr = read_all(&mut streams.stderr)?;
        let status = streams.wait().map_err(ClankerdError::from)?;
        let _ = self.machine.stop(Duration::from_secs(10));
        self.machine.remove(true).map_err(ClankerdError::from)?;
        Ok(CollectedOutput {
            stdout,
            stderr,
            exit_code: Some(status.exit_code),
        })
    }
}

/// Result of `machine run`: detached runs return their operation;
/// foreground runs return a stream.
#[derive(uniffi::Enum)]
pub enum MachineRunResult {
    Detached(Vec<Operation>),
    Foreground(std::sync::Arc<MachineRunStream>),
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
