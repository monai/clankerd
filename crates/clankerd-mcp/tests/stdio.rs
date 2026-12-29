use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

fn send(input: &mut impl Write, msg: Value) {
    writeln!(input, "{msg}").unwrap();
}
fn channel_names() -> (&'static str, &'static str) {
    match std::env::var("CKBUILD_CHANNEL").as_deref() {
        Ok("stable") => ("clankerd-mcp", "clankerd"),
        _ => ("clankerd-mcp-dev", "clankerd-dev"),
    }
}

fn receive(output: &mut impl BufRead) -> Value {
    let mut line = String::new();
    assert_ne!(output.read_line(&mut line).unwrap(), 0);
    serde_json::from_str(&line).unwrap()
}

#[test]
fn state_directory_uses_per_user_defaults_then_environment_then_flag() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let data = dir.path().join("data");
    let runtime = dir.path().join("run");
    let cache = dir.path().join("cache");
    let env_state = dir.path().join("env-state");
    let flag_state = dir.path().join("flag-state");

    let start = |env_state: Option<&std::path::Path>, flag_state: Option<&std::path::Path>| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_clankerd-mcp"));
        command
            .env("HOME", &home)
            .env("XDG_DATA_HOME", &data)
            .env("XDG_RUNTIME_DIR", &runtime)
            .env("XDG_CACHE_HOME", &cache)
            .env_remove("CLANKERD_STATE_DIR");
        if let Some(state) = env_state {
            command.env("CLANKERD_STATE_DIR", state);
        }
        if let Some(state) = flag_state {
            command.arg("--state-dir").arg(state);
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        send(
            &mut input,
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
                "protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"tests","version":"1"}
            }}),
        );
        assert_eq!(
            receive(&mut output)["result"]["serverInfo"]["name"],
            channel_names().0
        );
        drop(input);
        assert!(child.wait().unwrap().success());
    };

    start(None, None);
    let directory = channel_names().1;
    let (default_state, default_cache) = if cfg!(target_os = "macos") {
        (
            home.join("Library/Application Support").join(directory),
            home.join("Library/Caches").join(directory),
        )
    } else {
        (data.join(directory), cache.join(directory))
    };
    assert!(default_state.is_dir());
    assert!(default_cache.is_dir());
    if cfg!(not(target_os = "macos")) {
        // macOS derives the runtime dir from confstr, not XDG_RUNTIME_DIR.
        assert!(runtime.join(directory).is_dir());
    }

    start(Some(&env_state), Some(&flag_state));
    assert!(flag_state.join("runtime").is_dir());
    assert!(flag_state.join("cache").is_dir());
    assert!(!env_state.exists());

    start(Some(&env_state), None);
    assert!(env_state.join("runtime").is_dir());
    assert!(env_state.join("cache").is_dir());
}

#[cfg(target_os = "linux")]
fn internal_local_guestd(command: &mut Command, dir: &std::path::Path) {
    let guestd = test_support::build_binary("clankerd-guestd");
    let environment = dir.join("environment");
    test_support::write_guest_management_environment(&environment);
    command
        .env("CLANKERD_INTERNAL_LOCAL_GUESTD", guestd)
        .env(
            "CLANKERD_INTERNAL_VMSPAWN",
            test_support::build_binary("clankerd-vmspawn"),
        )
        .env(
            "CLANKERD_INTERNAL_GUEST_MANAGEMENT_ENVIRONMENT_SOURCE",
            environment,
        );
}

#[test]
fn lists_canonical_tools_and_returns_structured_results() {
    let dir = tempfile::tempdir().unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_clankerd-mcp"));
    command.arg("--state-dir").arg(dir.path());
    #[cfg(target_os = "linux")]
    internal_local_guestd(&mut command, dir.path());
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    send(
        &mut input,
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"tests","version":"1"}
        }}),
    );
    assert_eq!(
        receive(&mut output)["result"]["serverInfo"]["name"],
        channel_names().0
    );
    send(
        &mut input,
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    );
    send(
        &mut input,
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
    );
    let list = receive(&mut output);
    let tools = list["result"]["tools"].as_array().unwrap();
    let names = tools
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        names,
        [
            "helper_install",
            "helper_status",
            "helper_uninstall",
            "image_ls",
            "image_pull",
            "image_rm",
            "machine_create",
            "machine_exec",
            "machine_exec_result",
            "machine_inspect",
            "machine_kill",
            "machine_logs",
            "machine_ls",
            "machine_reimage",
            "machine_rm",
            "machine_run",
            "machine_start",
            "machine_stop",
            "machine_update",
            "network_create",
            "network_inspect",
            "network_ls",
            "network_rm",
            "volume_create",
            "volume_inspect",
            "volume_ls",
            "volume_rm",
        ]
        .into_iter()
        .collect()
    );
    for tool in tools {
        for property in tool["inputSchema"]["properties"]
            .as_object()
            .unwrap()
            .keys()
        {
            assert!(
                !property.contains("internal"),
                "internal property {property} in tool {}",
                tool["name"]
            );
        }
        assert!(!tool["description"].as_str().unwrap().is_empty());
        let schema = &tool["inputSchema"];
        let boolean = match tool["name"].as_str().unwrap() {
            "machine_ls" => Some("all"),
            "machine_run" => Some("detach"),
            "machine_rm" | "image_rm" => Some("force"),
            _ => None,
        };
        if let Some(name) = boolean {
            let property = &schema["properties"][name];
            assert_eq!(property["type"], "boolean");
            assert!(property.get("enum").is_none(), "{property}");
        }
        if tool["name"] == "network_create" {
            assert_eq!(
                schema["properties"]["mode"]["enum"],
                json!(["shared", "host-only", "bridged"])
            );
            assert_eq!(
                schema["properties"]["bridge_interface"]["type"],
                json!("string")
            );
            assert_eq!(schema["properties"]["subnet"]["type"], json!("array"));
            assert_eq!(
                schema["properties"]["subnet"]["items"]["type"],
                json!("string")
            );
        }
        if tool["name"] == "machine_inspect" {
            assert_eq!(schema["properties"]["machines"]["type"], "array");
            assert_eq!(schema["properties"]["machines"]["items"]["type"], "string");
        }
        if tool["name"] == "machine_run" {
            for (name, grammar) in [
                ("mount", "readonly[=true|false]"),
                ("volume", "SOURCE:/GUEST[:ro|rw]"),
                ("socket", "host=/HOST,guest=/GUEST"),
                ("socket", "absolute non-root paths"),
            ] {
                let description = schema["properties"][name]["description"].as_str().unwrap();
                assert!(description.contains(grammar), "{name}: {description}");
            }
        }
        assert_eq!(schema["additionalProperties"], false);
        for disallowed in ["output", "state_dir", "interactive", "tty", "restart"] {
            assert!(schema["properties"].get(disallowed).is_none());
        }
    }
    send(
        &mut input,
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{
            "name":"machine_ls","arguments":{"all":true}
        }}),
    );
    assert_eq!(
        receive(&mut output)["result"]["structuredContent"]["result"],
        json!([])
    );
    send(
        &mut input,
        json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{
            "name":"machine_ls","arguments":{"all":"true"}
        }}),
    );
    let invalid = receive(&mut output);
    assert_eq!(invalid["result"]["isError"], true);
    assert_eq!(
        invalid["result"]["structuredContent"]["error"]["kind"],
        "invalid_parameter"
    );
    #[cfg(target_os = "linux")]
    {
        let mut call = |name, args| {
            send(
                &mut input,
                json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{
                    "name":name,"arguments":args
                }}),
            );
            receive(&mut output)["result"].clone()
        };
        let completed = call(
            "machine_run",
            json!({
                "image":"test","name":"foreground","cmd":["/bin/sh","-c","printf output; printf error >&2; exit 7"]
            }),
        );
        let result = &completed["structuredContent"];
        assert_eq!(completed["isError"], true, "{completed}");
        assert_eq!(result["exit_code"], 7, "{completed}");
        assert_eq!(result["stdout"]["text"], "output");
        assert_eq!(result["stderr"]["text"], "error");

        let timed = call(
            "machine_run",
            json!({
                "image":"test","name":"timeout","cmd":["/bin/sleep","30"],"timeout_seconds":1
            }),
        );
        assert_eq!(timed["structuredContent"]["state"], "timed_out", "{timed}");
        assert_eq!(
            call("machine_ls", json!({"all":true}))["structuredContent"]["result"],
            json!([])
        );

        let detached = call(
            "machine_run",
            json!({
                "image":"test","name":"detached","cmd":["/bin/sh","-c","echo from-guest; exec sleep 30"],"detach":true
            }),
        );
        assert_eq!(
            detached["structuredContent"]["state"], "started",
            "{detached}"
        );
        let result = &detached["structuredContent"];
        assert_eq!(result["target"], "detached", "{detached}");

        let duplicate = call(
            "machine_run",
            json!({"image":"test","name":"detached","cmd":["/bin/sleep","30"],"detach":true}),
        );
        assert_eq!(duplicate["isError"], true, "{duplicate}");
        let failure = &duplicate["structuredContent"];
        assert_eq!(failure["target"], "detached", "{duplicate}");
        assert_eq!(failure.get("id"), Some(&Value::Null), "{duplicate}");
        assert_eq!(failure["error"]["kind"], "conflict", "{duplicate}");

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let logs = call("machine_logs", json!({"machine":"detached"}));
            if logs["structuredContent"]["output"]["text"]
                .as_str()
                .is_some_and(|text| text.contains("from-guest"))
            {
                break;
            }
            assert!(std::time::Instant::now() < deadline, "{logs}");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let removed = call("machine_rm", json!({"machines":["detached"],"force":true}));
        assert_eq!(
            removed["structuredContent"]["result"][0]["success"], true,
            "{removed}"
        );
        assert_eq!(
            result["id"], removed["structuredContent"]["result"][0]["id"],
            "{detached}"
        );

        let unnamed = call(
            "machine_run",
            json!({"image":"test","cmd":["/bin/sleep","30"],"detach":true}),
        );
        let result = &unnamed["structuredContent"];
        assert_eq!(result["state"], "started", "{unnamed}");
        assert_eq!(result.get("target"), Some(&Value::Null), "{unnamed}");
        let removed = call(
            "machine_rm",
            json!({"machines":[result["id"]],"force":true}),
        );
        assert_eq!(
            removed["structuredContent"]["result"][0]["success"], true,
            "{removed}"
        );

        let offline = call(
            "machine_run",
            json!({"image":"test","name":"offline","network":"none","cmd":["/bin/sleep","30"],"detach":true}),
        );
        assert_eq!(
            offline["structuredContent"]["state"], "started",
            "{offline}"
        );
        let inspected = call("machine_inspect", json!({"machines":["offline"]}));
        assert_eq!(
            inspected["structuredContent"]["result"][0]["host_config"]["virtual_network"],
            Value::Null,
            "{inspected}"
        );
        assert_eq!(
            inspected["structuredContent"]["result"][0]["network_status"],
            Value::Null,
            "{inspected}"
        );
        let removed = call("machine_rm", json!({"machines":["offline"],"force":true}));
        assert_eq!(
            removed["structuredContent"]["result"][0]["success"], true,
            "{removed}"
        );

        let failed = call(
            "machine_run",
            json!({"image":"test","network":"missing-network","cmd":["/bin/sleep","30"],"detach":true}),
        );
        assert_eq!(failed["isError"], true, "{failed}");
        let failure = &failed["structuredContent"];
        assert_eq!(failure.get("target"), Some(&Value::Null), "{failed}");
        assert_eq!(failure.get("id"), Some(&Value::Null), "{failed}");
    }
    drop(input);
    assert!(child.wait().unwrap().success());
}

#[cfg(target_os = "linux")]
#[test]
fn foreground_run_retains_a_prefix_of_each_output_stream() {
    let dir = tempfile::tempdir().unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_clankerd-mcp"));
    command.arg("--state-dir").arg(dir.path());
    internal_local_guestd(&mut command, dir.path());
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    send(
        &mut input,
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"tests","version":"1"}
        }}),
    );
    assert!(receive(&mut output).get("result").is_some());
    send(
        &mut input,
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    );
    send(
        &mut input,
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{
            "name":"machine_run","arguments":{
                "image":"test","name":"large-output",
                "cmd":["/bin/sh","-c","printf '%0100000d' 0; printf '%0100000d' 1 >&2"]
            }
        }}),
    );
    let response = receive(&mut output);
    let result = &response["result"]["structuredContent"];
    assert_eq!(result["state"], "exited");
    assert_eq!(result["exit_code"], 0);
    for stream in ["stdout", "stderr"] {
        let captured = &result[stream];
        assert_eq!(captured["total_bytes"], 100_000);
        assert_eq!(captured["truncated"], true);
        let prefix = captured["text"].as_str().unwrap();
        assert_eq!(prefix.len(), 64 * 1024);
        assert!(prefix.bytes().all(|byte| byte == b'0'));
    }
    drop(input);
    assert!(child.wait().unwrap().success());
}
