use clankerd_commands::{Command, MachineCommand, describe_contract, parse_command};
use serde_json::{Value, json};

fn parse_machine(action: &str, arguments: &Value) -> Result<Command, String> {
    parse_command("machine", action, arguments.as_object().unwrap())
}

#[test]
fn describe_contract_omits_internal_options_but_keeps_public_ones() {
    let contract = describe_contract();
    let mut internal: Vec<String> = Vec::new();
    fn walk(value: &Value, internal: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                for key in ["name", "long", "environment"] {
                    if let Some(Value::String(text)) = map.get(key)
                        && text.starts_with("internal")
                    {
                        internal.push(format!("{key}={text}"));
                    }
                }
                for child in map.values() {
                    walk(child, internal);
                }
            }
            Value::Array(items) => {
                for item in items {
                    walk(item, internal);
                }
            }
            _ => {}
        }
    }
    walk(&contract, &mut internal);
    assert!(internal.is_empty(), "internal options leaked: {internal:?}");
}

#[test]
fn guest_paths_reject_root_aliases_and_dot_components() {
    for path in ["/", "//", "", "/data/.", "/data/../other"] {
        let arguments = json!({"image": "example", "volume": [format!("data:{path}")]});
        assert!(
            parse_machine("create", &arguments).is_err(),
            "expected machine create to reject {arguments}, got a command"
        );
    }
    let arguments = json!({"image": "example", "volume": ["data://data//nested/"]});
    parse_machine("create", &arguments).unwrap_or_else(|error| {
        panic!("expected machine create to accept {arguments}, got {error}");
    });
}

#[test]
fn structured_create_preserves_guest_argv() {
    let argv = ["--guest-command", "--", "--name", ""];
    let arguments = json!({"image": "example", "cmd": argv});
    let command = parse_machine("create", &arguments).unwrap_or_else(|error| {
        panic!("expected machine create to accept {arguments}, got {error}");
    });
    let Command::Machine(machine) = command else {
        panic!("expected a machine command for {arguments}, got a different resource");
    };
    let MachineCommand::Create(create) = *machine else {
        panic!("expected machine create for {arguments}, got a different action");
    };
    assert_eq!(
        create.cmd, argv,
        "machine create changed argv in {arguments}"
    );
}

#[test]
fn rejects_arguments_outside_the_shared_contract() {
    for (action, arguments) in [
        ("create", json!({"image": "example", "unexpected": true})),
        (
            "create",
            json!({"image": "example", "network": "test", "bridge_interface": "en0"}),
        ),
        ("create", json!({"image": "example", "name": null})),
        ("create", json!({"image": "example", "cpus": "2"})),
        ("run", json!({"image": "example", "detach": "true"})),
        ("create", json!({"name": "missing-image", "cmd": ["true"]})),
        ("update", json!({"machines": ["sample"]})),
        ("exec", json!({"machine": "sample"})),
        ("exec", json!({"machine": "sample", "cmd": []})),
    ] {
        if parse_machine(action, &arguments).is_ok() {
            panic!("expected machine {action} to reject {arguments}, got a command");
        }
    }
}

#[test]
fn none_is_accepted_for_create_run_and_update_and_omission_is_distinct() {
    use clankerd_commands::{CreateArgs, HostArgs, RunArgs, UpdateArgs};
    let host_of = |command: Command| -> HostArgs {
        match command {
            Command::Machine(machine) => match *machine {
                MachineCommand::Create(CreateArgs { host, .. }) => host,
                MachineCommand::Run(RunArgs { create, .. }) => create.host,
                MachineCommand::Update(UpdateArgs { host, .. }) => host,
                _ => panic!("expected create, run or update"),
            },
            _ => panic!("expected a machine command"),
        }
    };
    for (action, arguments) in [
        ("create", json!({"image": "example", "network": "none"})),
        ("run", json!({"image": "example", "network": "none"})),
        ("update", json!({"machines": ["sample"], "network": "none"})),
    ] {
        assert_eq!(
            host_of(parse_machine(action, &arguments).unwrap()).virtual_network_reference,
            Some("none".to_owned()),
            "{action} should accept none"
        );
    }
    assert_eq!(
        host_of(parse_machine("create", &json!({"image": "example"})).unwrap())
            .virtual_network_reference,
        None
    );
    assert_eq!(
        host_of(parse_machine("update", &json!({"machines": ["sample"], "cpus": 2})).unwrap())
            .virtual_network_reference,
        None
    );
}
