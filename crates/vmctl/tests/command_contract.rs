mod common;
use common::{guestd, text, vmctl};

#[test]
fn canonical_machine_hierarchy_and_shortcuts_share_required_operands() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    for action in [
        "create", "run", "start", "stop", "kill", "update", "inspect", "rm", "exec", "logs",
        "reimage",
    ] {
        for args in [vec!["machine", action], vec![action]] {
            let out = vmctl(dir.path(), &guestd, &args);
            assert_eq!(
                out.status.code(),
                Some(2),
                "{args:?}: {}",
                text(&out.stderr)
            );
        }
    }
    for resource in ["network", "volume"] {
        for action in ["create", "inspect", "rm"] {
            let out = vmctl(dir.path(), &guestd, &[resource, action]);
            assert_eq!(
                out.status.code(),
                Some(2),
                "{resource} {action}: {}",
                text(&out.stderr)
            );
        }
    }
}

#[test]
fn partial_inspection_emits_successes_in_input_order_and_reports_each_failed_target() {
    for resource in ["machine", "network", "volume"] {
        let dir = tempfile::tempdir().unwrap();
        let guestd = guestd();
        let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
        for name in ["first", "last"] {
            let mut args = vec![resource, "create"];
            if resource == "machine" {
                args.extend(["--name", name, "img", "true"]);
            } else {
                args.push(name);
            }
            let out = v(&args);
            assert!(out.status.success(), "{}", text(&out.stderr));
        }
        let out = v(&[
            resource,
            "inspect",
            "--output",
            "json",
            "missing",
            "last",
            "first",
            "other-missing",
        ]);
        assert_eq!(out.status.code(), Some(1));
        let records: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(records.as_array().unwrap().len(), 2);
        assert_eq!(records[0]["name"], "last");
        assert_eq!(records[1]["name"], "first");
        let errors: Vec<serde_json::Value> = text(&out.stderr)
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(errors.len(), 2);
        for (error, target) in errors.iter().zip(["missing", "other-missing"]) {
            assert_eq!(error["target"], target);
            assert_eq!(error["origin"], "operation");
            assert_eq!(error["kind"], "NotFound");
        }
    }
}

#[test]
fn invalid_invocations_are_rejected_before_execution() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let _cleanup = common::cleanup_on_drop(dir.path(), &guestd);
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    for args in [
        vec!["machine", "ls", "--state-dir", "/tmp/invalid"],
        vec!["create", "--name", "one", "--name", "two", "img"],
        vec!["kill", "--signal", "TERM", "missing"],
        vec!["rm", "-v", "missing"],
        vec!["run", "--output", "json", "img", "true"],
        vec!["exec", "missing"],
        vec!["exec", "--output", "json", "missing", "true"],
    ] {
        let out = v(&args);
        assert_eq!(
            out.status.code(),
            Some(2),
            "{args:?}: {}",
            text(&out.stderr)
        );
    }
}

#[test]
fn guest_tails_and_end_of_options_preserve_literal_arguments() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    let guest = [
        "--memory",
        "2G",
        "--help",
        "--output=json",
        "",
        "--",
        "tail",
    ];
    let mut args = vec!["create", "--name", "literal", "img"];
    args.extend(guest);
    let out = v(&args);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let info: serde_json::Value =
        serde_json::from_slice(&v(&["inspect", "literal"]).stdout).unwrap();
    assert_eq!(info[0]["config"]["cmd"], serde_json::json!(guest));
    assert!(info[0]["host_config"]["memory"].is_null());
    let out = v(&[
        "create",
        "--name",
        "dash-image",
        "--",
        "-image",
        "echo",
        "--",
        "tail",
    ]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let info: serde_json::Value =
        serde_json::from_slice(&v(&["inspect", "dash-image"]).stdout).unwrap();
    assert_eq!(info[0]["config"]["image"], "-image");
    assert_eq!(
        info[0]["config"]["cmd"],
        serde_json::json!(["echo", "--", "tail"])
    );
}

#[test]
fn named_volume_spellings_normalize_identically() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    for (name, flags) in [
        ("short", vec!["-v", "data:/storage"]),
        (
            "typed",
            vec!["--mount", "type=volume,source=data,target=/storage"],
        ),
    ] {
        let mut args = vec!["create", "--name", name];
        args.extend(flags);
        args.extend(["img", "true"]);
        let out = v(&args);
        assert!(out.status.success(), "{}", text(&out.stderr));
    }
    let a: serde_json::Value =
        serde_json::from_slice(&v(&["inspect", "short", "typed"]).stdout).unwrap();
    assert_eq!(a[0]["host_config"]["mounts"], a[1]["host_config"]["mounts"]);
}

#[test]
fn multiple_named_volume_spellings_preserve_collection_order() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    let out = v(&[
        "create",
        "--name",
        "multi",
        "-v",
        "one:/a",
        "--mount",
        "type=volume,source=two,target=/b",
        "img",
        "true",
    ]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let inspected = v(&["inspect", "multi"]);
    let machines: serde_json::Value = serde_json::from_slice(&inspected.stdout).unwrap();
    assert_eq!(machines[0]["host_config"]["mounts"][0]["name"], "one");
    assert_eq!(machines[0]["host_config"]["mounts"][1]["name"], "two");
}

#[test]
fn mount_targets_are_unique_across_spellings() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    let out = v(&[
        "create",
        "-v",
        "data:/same",
        "--mount",
        "type=volume,source=data,target=/same",
        "img",
        "true",
    ]);
    assert!(!out.status.success());
    assert!(text(&out.stderr).contains("duplicate mount target"));
}

#[test]
fn exported_contract_is_deterministic_and_describes_public_resources() {
    let command = || {
        std::process::Command::new(env!("CARGO_BIN_EXE_vmctl"))
            .arg("--describe-contract")
            .output()
            .unwrap()
    };
    let a = command();
    let b = command();
    assert!(a.status.success(), "{}", text(&a.stderr));
    assert_eq!(a.stdout, b.stdout);
    let contract: serde_json::Value = serde_json::from_slice(&a.stdout).unwrap();
    assert_eq!(contract["exit_codes"]["invalid_invocation"], 2);
    assert_eq!(
        contract["schemas"]["machine"]["properties"]["created"]["type"],
        "integer"
    );
    let commands = contract["command"]["commands"].as_array().unwrap();
    let find = |nodes: &serde_json::Value, name: &str| {
        nodes
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["name"] == name)
            .cloned()
            .unwrap()
    };
    for resource in ["machine", "image", "network", "volume"] {
        let actions = &find(&contract["command"]["commands"], resource)["commands"];
        let list = find(actions, "ls");
        assert!(
            !list["result"]["table_columns"]
                .as_array()
                .unwrap()
                .is_empty(),
            "{resource}"
        );
        assert!(list["result"]["batch"].is_null(), "{resource}");
        let remove = find(actions, "rm");
        assert_eq!(
            remove["result"]["table_columns"],
            serde_json::json!([]),
            "{resource}"
        );
        assert!(remove["result"]["batch"].is_string(), "{resource}");
    }
    let run = commands.iter().find(|c| c["name"] == "run").unwrap();
    let arguments = &run["arguments"];
    // Bridged is a network mode now, not a machine option.
    assert!(
        arguments
            .as_array()
            .unwrap()
            .iter()
            .all(|arg| arg["name"] != "bridge_interface")
    );
    assert_eq!(
        find(arguments, "network")["conflicts"],
        serde_json::json!([])
    );
    let network = commands.iter().find(|c| c["name"] == "network").unwrap();
    let create = network["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "create")
        .unwrap();
    assert_eq!(
        find(&create["arguments"], "mode")["values"],
        serde_json::json!(["shared", "host-only", "bridged"])
    );
    assert_eq!(
        find(&create["arguments"], "bridge_interface")["long"],
        "bridge-interface"
    );
    assert_eq!(
        find(arguments, "output")["condition"]["requires"]["detach"],
        true
    );
    assert_eq!(
        find(arguments, "output")["condition"].get("unless_value"),
        None
    );
    assert!(run["result"]["batch"].is_null());
    assert_eq!(run["result"]["table_columns"], serde_json::json!([]));
}

#[test]
fn machine_lists_emit_records_matching_the_summary_contract() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    let out = v(&["--describe-contract"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let contract: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let commands = contract["command"]["commands"].as_array().unwrap();
    let machine = commands.iter().find(|c| c["name"] == "machine").unwrap();
    let actions = machine["commands"].as_array().unwrap();
    let list = actions.iter().find(|c| c["name"] == "ls").unwrap();
    let inspect = actions.iter().find(|c| c["name"] == "inspect").unwrap();
    let ps = commands.iter().find(|c| c["name"] == "ps").unwrap();
    assert_eq!(list["result"]["schema"], "machine_summary");
    assert_eq!(ps["result"], list["result"]);
    assert_eq!(list["result"]["default_stdout"], "table");
    assert_eq!(
        list["result"]["allowed_output"],
        serde_json::json!(["table", "json"])
    );
    assert_eq!(inspect["result"]["schema"], "machine");
    let columns = ["MACHINE ID", "IMAGE", "STATUS", "NAMES"];
    assert_eq!(list["result"]["table_columns"], serde_json::json!(columns));

    let schema = &contract["schemas"]["machine_summary"];
    let summary_fields = schema["properties"].as_object().unwrap();
    let mut inspect_fields = contract["schemas"]["machine"]["properties"]
        .as_object()
        .unwrap()
        .clone();
    assert!(inspect_fields.remove("workload").is_some());
    assert_eq!(summary_fields, &inspect_fields);
    let validator = jsonschema::validator_for(schema).unwrap();

    let created = v(&["create", "--name", "example", "img", "true"]);
    assert!(created.status.success(), "{}", text(&created.stderr));
    let canonical = v(&["machine", "ls", "-a", "--output", "json"]);
    let shortcut = v(&["ps", "-a", "--output", "json"]);
    for out in [&canonical, &shortcut] {
        assert!(out.status.success(), "{}", text(&out.stderr));
    }
    assert_eq!(canonical.stdout, shortcut.stdout);
    let records: Vec<serde_json::Value> = serde_json::from_slice(&canonical.stdout).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0]["name"], "example");
    assert!(records[0].get("workload").is_none());
    validator.validate(&records[0]).unwrap();

    for args in [&["machine", "ls"][..], &["ps", "--output", "table"][..]] {
        let out = v(args);
        assert!(out.status.success(), "{}", text(&out.stderr));
        let table = text(&out.stdout);
        let header = table.lines().next().unwrap();
        assert_eq!(
            header.split_whitespace().collect::<Vec<_>>(),
            ["MACHINE", "ID", "IMAGE", "STATUS", "NAMES"]
        );
    }
}

#[test]
fn exported_bind_schema_requires_exactly_the_supported_semantics() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_vmctl"))
        .arg("--describe-contract")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    let contract: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let validator = jsonschema::validator_for(&contract["schemas"]["machine"]).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let created = vmctl(
        dir.path(),
        &guestd,
        &[
            "create",
            "--name",
            "example",
            "-v",
            "/tmp:/shared",
            "img",
            "true",
        ],
    );
    assert!(created.status.success(), "{}", text(&created.stderr));
    let inspected = vmctl(dir.path(), &guestd, &["inspect", "example"]);
    assert!(inspected.status.success(), "{}", text(&inspected.stderr));
    let records: serde_json::Value = serde_json::from_slice(&inspected.stdout).unwrap();
    let mut record = records[0].clone();
    for semantics in ["simplified", "complete"] {
        record["host_config"]["mounts"][0]["semantics"] = serde_json::json!(semantics);
        validator.validate(&record).unwrap();
    }
    for invalid in [
        serde_json::json!("unknown"),
        serde_json::json!(""),
        serde_json::json!("Complete"),
        serde_json::json!(1),
        serde_json::Value::Null,
    ] {
        record["host_config"]["mounts"][0]["semantics"] = invalid;
        assert!(!validator.is_valid(&record), "schema accepted {record}");
    }
    record["host_config"]["mounts"][0]
        .as_object_mut()
        .unwrap()
        .remove("semantics");
    assert!(
        !validator.is_valid(&record),
        "schema accepted missing semantics"
    );
}

#[test]
fn action_help_groups_options_and_excludes_global_flags() {
    for args in [
        vec!["machine", "create", "--help"],
        vec!["create", "--help"],
    ] {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_vmctl"))
            .args(args)
            .output()
            .unwrap();
        let help = text(&out.stdout);
        assert!(out.status.success());
        assert!(
            help.contains("Host configuration:")
                && help.contains("Storage and sockets:")
                && help.contains("Networking:"),
            "{help}"
        );
        assert!(!help.contains("--state-dir") && !help.contains("--network-mode"));
    }
}

#[test]
fn json_output_applies_to_execution_errors_after_clap_parses_the_invocation() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let malformed = vmctl(
        dir.path(),
        &guestd,
        &["stop", "--output=json", "--time", "invalid", "missing"],
    );
    let stderr = text(&malformed.stderr);
    assert_eq!(malformed.status.code(), Some(2), "{stderr}");
    assert!(
        stderr.starts_with("error:") && stderr.contains("--time"),
        "{stderr}"
    );
    assert!(malformed.stdout.is_empty());

    let args = ["stop", "missing", "--time", "5", "--output=json"];
    let out = vmctl(dir.path(), &guestd, &args);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{args:?}: {stderr}");
    let error: serde_json::Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(error["origin"], "operation");
    assert_eq!(error["kind"], "NotFound");
    assert_eq!(error["target"], "missing");
    let records: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(records[0]["error"], error);
}

#[test]
fn explicit_global_values_override_environment() {
    let dir = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let out = common::command(
        dir.path(),
        &guestd,
        &[
            "--state-dir",
            other.path().to_str().unwrap(),
            "create",
            "--name",
            "precedence",
            "-e",
            "KEY=first",
            "-e",
            "KEY=last",
            "img",
            "true",
        ],
    )
    .output()
    .unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        vmctl(dir.path(), &guestd, &["inspect", "precedence"])
            .status
            .code(),
        Some(1)
    );
    let out = common::command(
        dir.path(),
        &guestd,
        &[
            "--state-dir",
            other.path().to_str().unwrap(),
            "inspect",
            "precedence",
        ],
    )
    .output()
    .unwrap();
    let info: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(info[0]["name"], "precedence");
}

#[test]
fn mixed_mount_spellings_preserve_input_order() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let out = vmctl(
        dir.path(),
        &guestd,
        &[
            "create",
            "--mount",
            "type=bind,source=/tmp,target=/a",
            "-v",
            "/tmp:/b:ro",
            "--mount",
            "type=bind,source=/tmp,target=/c",
            "--name",
            "mixed",
            "img",
            "true",
        ],
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    let info: serde_json::Value =
        serde_json::from_slice(&vmctl(dir.path(), &guestd, &["inspect", "mixed"]).stdout).unwrap();
    let targets: Vec<_> = info[0]["host_config"]["mounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["target"].as_str().unwrap())
        .collect();
    assert_eq!(targets, ["/a", "/b", "/c"]);
}

#[test]
fn foreground_output_is_byte_correct_without_opening_stdin() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let _cleanup = common::cleanup_on_drop(dir.path(), &guestd);
    let out = vmctl(
        dir.path(),
        &guestd,
        &[
            "machine",
            "run",
            "--name",
            "bytes",
            "img",
            "sh",
            "-c",
            "printf '\\377\\000out'; printf '\\376err' >&2; exit 7",
        ],
    );
    assert_eq!(out.status.code(), Some(7), "{}", text(&out.stderr));
    assert_eq!(out.stdout, b"\xff\0out");
    assert_eq!(out.stderr, b"\xfeerr");
    let rejected = vmctl(dir.path(), &guestd, &["exec", "bytes", "true"]);
    assert_eq!(rejected.status.code(), Some(1));
    assert!(text(&rejected.stderr).contains("no such machine"));
}

#[test]
fn lists_use_shared_tables_and_typed_json_for_every_resource() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    for resource in ["machine", "image", "network", "volume"] {
        let invoke = |args: &[&str]| {
            common::command(dir.path(), &guestd, args)
                .env("CLANKERD_CACHE_DIR", dir.path().join("cache"))
                .output()
                .unwrap()
        };
        let default = invoke(&[resource, "ls"]);
        assert!(default.status.success(), "{}", text(&default.stderr));
        assert_eq!(text(&default.stdout).lines().count(), 1);
        let table = invoke(&[resource, "ls", "--output", "table"]);
        assert!(table.status.success(), "{}", text(&table.stderr));
        assert_eq!(table.stdout, default.stdout, "{resource}");
        let invalid = invoke(&[resource, "ls", "--output", "csv"]);
        assert_eq!(invalid.status.code(), Some(2), "{resource}");
        let json = invoke(&[resource, "ls", "--output", "json"]);
        assert!(json.status.success());
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&json.stdout).unwrap(),
            serde_json::json!([])
        );
    }
}

#[test]
fn stopped_membership_switching_to_a_bridged_network() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let v = |args: &[&str]| vmctl(dir.path(), &guestd, args);
    assert!(v(&["network", "create", "team"]).status.success());
    assert!(
        v(&[
            "network",
            "create",
            "--mode",
            "bridged",
            "--bridge-interface",
            "en0",
            "lan"
        ])
        .status
        .success()
    );
    assert!(
        v(&[
            "create",
            "--name",
            "saved",
            "--network",
            "team",
            "img",
            "true"
        ])
        .status
        .success()
    );
    assert!(v(&["update", "--network", "lan", "saved"]).status.success());
    let out = v(&["inspect", "saved"]);
    let info: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let lan = v(&["network", "inspect", "lan"]);
    let lan_id = serde_json::from_slice::<serde_json::Value>(&lan.stdout).unwrap()[0]["id"].clone();
    assert_eq!(info[0]["host_config"]["virtual_network"], lan_id);
    assert!(info[0]["host_config"].get("ipv6_prefix").is_none());
    assert!(
        info[0]["host_config"]
            .get("network_attachment_mode")
            .is_none()
    );
    assert!(info[0]["host_config"].get("bridge_interface").is_none());
    assert!(v(&["network", "rm", "team"]).status.success());
}

#[test]
fn metadata_shortcuts_share_canonical_result_contracts() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_vmctl"))
        .arg("--describe-contract")
        .output()
        .unwrap();
    let metadata: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let commands = metadata["command"]["commands"].as_array().unwrap();
    for (shortcut, resource, action) in [
        ("create", "machine", "create"),
        ("run", "machine", "run"),
        ("ps", "machine", "ls"),
        ("inspect", "machine", "inspect"),
        ("start", "machine", "start"),
        ("stop", "machine", "stop"),
        ("kill", "machine", "kill"),
        ("update", "machine", "update"),
        ("reimage", "machine", "reimage"),
        ("rm", "machine", "rm"),
        ("exec", "machine", "exec"),
        ("logs", "machine", "logs"),
        ("pull", "image", "pull"),
        ("images", "image", "ls"),
        ("rmi", "image", "rm"),
    ] {
        let group = commands.iter().find(|c| c["name"] == resource).unwrap();
        let canonical = group["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == action)
            .unwrap();
        let alias = commands.iter().find(|c| c["name"] == shortcut).unwrap();
        assert_eq!(alias["result"], canonical["result"], "{shortcut}");
        assert_eq!(alias["arguments"], canonical["arguments"], "{shortcut}");
    }
}

#[test]
fn metadata_declares_effective_defaults_separately_from_omitted_updates() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_vmctl"))
        .arg("--describe-contract")
        .output()
        .unwrap();
    let metadata: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let commands = metadata["command"]["commands"].as_array().unwrap();
    let machine = commands.iter().find(|c| c["name"] == "machine").unwrap();
    let actions = machine["commands"].as_array().unwrap();
    let create = actions.iter().find(|c| c["name"] == "create").unwrap();
    let arg = |command: &serde_json::Value, name: &str| {
        command["arguments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["name"] == name)
            .unwrap()
            .clone()
    };
    assert_eq!(arg(create, "pull")["effective_default"]["value"], "missing");
    for action in actions
        .iter()
        .filter(|a| matches!(a["name"].as_str(), Some("create" | "run" | "update")))
    {
        let mount = arg(
            action,
            if action["name"] == "update" {
                "mount_add"
            } else {
                "mount"
            },
        );
        assert_eq!(mount["input"]["semantics"]["default"], "simplified");
        assert_eq!(
            mount["input"]["semantics"]["values"],
            serde_json::json!(["simplified", "complete"])
        );
    }
    for name in ["create", "run"] {
        let action = actions
            .iter()
            .find(|action| action["name"] == name)
            .unwrap();
        assert_eq!(
            arg(action, "network")["effective_default"]["value"],
            "default"
        );
    }
    let update = actions.iter().find(|c| c["name"] == "update").unwrap();
    assert_eq!(
        arg(update, "pull")["effective_default"]["source"],
        "preserve_saved_value"
    );
    let network = commands.iter().find(|c| c["name"] == "network").unwrap();
    let create = network["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "create")
        .unwrap();
    // `--subnet` repeats, so MCP sees an array; it has no default
    // range because the helper picks automatic subnets at first start.
    assert_eq!(arg(create, "subnet")["repetition"], "accumulate");
    assert_eq!(
        arg(create, "subnet")["effective_default"]["source"],
        "absent"
    );
    let volume = commands.iter().find(|c| c["name"] == "volume").unwrap();
    let create = volume["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "create")
        .unwrap();
    assert_eq!(
        arg(create, "size")["effective_default"]["value"],
        17179869184u64
    );
}

#[test]
fn repeated_environment_entries_use_the_last_value_for_each_key_in_the_guest() {
    let dir = tempfile::tempdir().unwrap();
    let guestd = guestd();
    let _cleanup = common::cleanup_on_drop(dir.path(), &guestd);
    let out = vmctl(
        dir.path(),
        &guestd,
        &[
            "run",
            "-e",
            "KEY=first",
            "-e",
            "OTHER=retained",
            "-e",
            "KEY=last",
            "img",
            "sh",
            "-c",
            "printf '%s %s' \"$KEY\" \"$OTHER\"",
        ],
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(out.stdout, b"last retained");
}

#[test]
fn state_dir_scopes_runtime_and_image_cache() {
    let root = tempfile::tempdir().unwrap();
    let state = root.path().join("state");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_vmctl"))
        .arg("--state-dir")
        .arg(&state)
        .args(["image", "ls", "--output", "json"])
        .env_remove("CLANKERD_RUNTIME_DIR")
        .env_remove("CLANKERD_CACHE_DIR")
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output);
    assert_eq!(output.stdout, b"[]\n");
    assert!(state.join("runtime").is_dir());
    assert!(state.join("cache").is_dir());
}
