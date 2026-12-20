mod jobs;
mod run;
mod tools;

use clankerd_commands::{
    Command, CommandResult, EngineOptions, MachineCommand, execute, parse_command,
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
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Parser)]
#[command(version, about = "Serve clankerd tools over MCP stdio")]
struct Options {
    /// Dedicated machine state directory, including its runtime and image cache.
    #[arg(long)]
    state_dir: PathBuf,
    /// Use the cacheless local guestd backend for Linux tests.
    #[cfg(target_os = "linux")]
    #[arg(long, hide = true)]
    dev_guestd: Option<PathBuf>,
    /// Serve plain HTTP for the specified image registry. Repeatable.
    #[arg(
        long = "insecure-registry",
        env = "CLANKERD_INSECURE_REGISTRIES",
        value_delimiter = ','
    )]
    insecure_registries: Vec<String>,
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
            Implementation::new("clankerd-mcp", env!("CARGO_PKG_VERSION")),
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
    let options = Options::parse();
    #[cfg(target_os = "linux")]
    let dev_guestd = options.dev_guestd;
    #[cfg(not(target_os = "linux"))]
    let dev_guestd = None;
    let dev_local = dev_guestd.is_some();
    let mut config = EngineOptions {
        state_dir: Some(options.state_dir),
        dev_guestd,
        insecure_registries: options.insecure_registries,
        ..EngineOptions::default()
    }
    .config(true);
    if dev_local {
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
