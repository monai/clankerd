mod jobs;
mod run;
mod tools;

use clankerd_commands::{
    Command, CommandResult, CommonEngineOptions, EngineOptions, MachineCommand, execute,
    parse_command,
};
use clap::Parser;
use libclankerd::{Engine, Error, ErrorKind};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, Implementation, ListToolsResult,
    PaginatedRequestParams, ServerCapabilities, ServerConfig,
};
use rmcp::service::{RequestContext, RoleServer};
use rmcp::{ErrorData, ServerHandler, ServiceExt};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

/// Run the clankerd MCP server over stdio.
#[derive(Parser)]
struct Options {
    #[command(flatten)]
    common: CommonEngineOptions,
    /// Internal: for clankerd's own tests. Not supported. Run guestd locally without an image cache for Linux tests.
    #[cfg(target_os = "linux")]
    #[arg(long, hide = true)]
    internal_local_guestd: Option<std::path::PathBuf>,
}

#[derive(Clone)]
struct Server {
    engine: Engine,
    jobs: Arc<Mutex<jobs::Jobs>>,
    tools: Arc<Vec<tools::Tool>>,
}

impl Server {
    fn invoke(&self, request: CallToolRequestParams) -> Result<(Value, bool), Error> {
        let tool = self
            .tools
            .iter()
            .find(|tool| tool.mcp.name == request.name)
            .ok_or_else(|| Error::invalid_parameter(format!("unknown tool {:?}", request.name)))?;
        let mut args = request.arguments.unwrap_or_default();
        let properties = tool.mcp.input_schema["properties"]
            .as_object()
            .expect("tool properties");
        if let Some(key) = args.keys().find(|key| !properties.contains_key(*key)) {
            return Err(Error::invalid_parameter(format!(
                "unexpected argument {key:?}"
            )));
        }
        let (command, timeout) = match &tool.action {
            tools::Action::Command { resource, action } => {
                let timeout = run::take_timeout(&mut args)?;
                let command =
                    parse_command(resource, action, &args).map_err(Error::invalid_parameter)?;
                (command, timeout)
            }
            tools::Action::Exec | tools::Action::ExecResult => {
                let result = match tool.action {
                    tools::Action::Exec => {
                        jobs::Jobs::exec(&self.jobs, &self.engine, Value::Object(args))?
                    }
                    _ => jobs::Jobs::result(&self.jobs, Value::Object(args))?,
                };
                let failed = matches!(
                    result["state"].as_str(),
                    Some("failed" | "timed_out" | "cancelled")
                ) || result["exit_code"].as_i64().is_some_and(|code| code != 0);
                return Ok((result, failed));
            }
        };
        let command = match command {
            Command::Machine(machine) => match *machine {
                MachineCommand::Run(args) => return run::run(&self.engine, args, timeout),
                _ => Command::Machine(machine),
            },
            other => other,
        };
        if matches!(
            &command,
            Command::Machine(machine)
                if matches!(**machine, MachineCommand::Ls { .. } | MachineCommand::Inspect { .. })
        ) {
            self.engine.refresh()?;
        }
        let result = execute(&self.engine, command)?;
        if let CommandResult::Logs(bytes) = result {
            let mut output = jobs::Output::default();
            output.append(&bytes);
            return Ok((json!({"output": output.view(0)?}), false));
        }
        let diagnostics = result.diagnostics();
        Ok((
            json!({"result": result.json(), "diagnostics": diagnostics}),
            result.exit_code() != 0,
        ))
    }
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(
            Implementation::new(libclankerd::channel::MCP_PROGRAM, env!("CARGO_PKG_VERSION")),
        )
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(
            self.tools.iter().map(|tool| tool.mcp.clone()).collect(),
        ))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let server = self.clone();
        let result = tokio::task::spawn_blocking(move || server.invoke(request))
            .await
            .unwrap_or_else(|_| Err(Error::system("tool execution failed")));
        Ok(CallToolResponse::Complete(match result {
            Ok((value, false)) => CallToolResult::structured(value),
            Ok((value, true)) => CallToolResult::structured_error(value),
            Err(error) => CallToolResult::structured_error(json!({"error": error_record(&error)})),
        }))
    }
}

fn error_record(error: &Error) -> Value {
    let kind = match error.kind() {
        ErrorKind::NotFound => "not_found",
        ErrorKind::Conflict => "conflict",
        ErrorKind::InvalidParameter => "invalid_parameter",
        ErrorKind::Unavailable => "unavailable",
        ErrorKind::System => "system",
    };
    json!({"kind": kind, "message": error.message()})
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let argv: Vec<String> = std::env::args().collect();
    if argv.get(1).map(String::as_str) == Some("--internal-fake-guest") {
        libclankerd::run_internal_fake_guest(&argv[2..])?;
        return Ok(());
    }
    let mut command = <Options as clap::CommandFactory>::command()
        .name(libclankerd::channel::MCP_PROGRAM)
        .bin_name(libclankerd::channel::MCP_PROGRAM)
        .version(format!(
            "{} ({})",
            env!("CARGO_PKG_VERSION"),
            libclankerd::channel::CHANNEL
        ));
    let matches = command.get_matches_mut();
    let options = <Options as clap::FromArgMatches>::from_arg_matches(&matches)
        .expect("clap arguments already validated");
    #[cfg(target_os = "linux")]
    let internal_local_guestd = options.internal_local_guestd;
    #[cfg(not(target_os = "linux"))]
    let internal_local_guestd = None;
    let internal_local = internal_local_guestd.is_some();
    let mut config = EngineOptions {
        common: options.common,
        internal_local_guestd,
        ..EngineOptions::default()
    }
    .config(true)?;
    if internal_local {
        config.cache_dir = None;
    }
    let engine = Engine::new(config)?;
    let jobs = Arc::new(Mutex::new(jobs::Jobs::default()));
    let server = Server {
        engine,
        jobs: jobs.clone(),
        tools: Arc::new(tools::catalogue()),
    };
    let stopped = server
        .serve(rmcp::transport::stdio())
        .await?
        .waiting()
        .await;
    jobs.lock().unwrap().close();
    stopped?;
    Ok(())
}
