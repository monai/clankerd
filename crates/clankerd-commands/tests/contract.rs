use clankerd_commands::{Command, MachineCommand, parse_command};
use serde_json::{Value, json};

fn parse(resource: &str, action: &str, arguments: Value) -> Result<Command, String> {
    parse_command(resource, action, arguments.as_object().unwrap())
}

#[test]
fn parses_configuration_and_preserves_guest_argv() {
    let Command::Machine(machine) = parse(
        "machine",
        "create",
        json!({
            "image": "example",
            "name": "sample",
            "cpus": 2,
            "memory": "512M",
            "env": ["KEY=value", "OTHER=two"],
            "volume": ["data:/data"],
            "cmd": ["--guest-command", "--", "--name", ""]
        }),
    )
    .unwrap() else {
        panic!("expected machine command");
    };
    let MachineCommand::Create(create) = *machine else {
        panic!("expected create");
    };
    assert_eq!(create.name.as_deref(), Some("sample"));
    assert_eq!(create.env, ["KEY=value", "OTHER=two"]);
    assert_eq!(create.mount.len(), 1);
    assert_eq!(create.cmd, ["--guest-command", "--", "--name", ""]);
}

#[test]
fn rejects_arguments_outside_the_shared_contract() {
    for (action, arguments) in [
        ("create", json!({"image": "example", "cpus": 0})),
        ("create", json!({"image": "example", "unexpected": true})),
        ("create", json!({"name": "missing-image", "cmd": ["true"]})),
        ("update", json!({"machines": ["sample"]})),
        ("exec", json!({"machine": "sample", "cmd": []})),
        ("run", json!({"image": "example", "restart": "always"})),
    ] {
        assert!(parse("machine", action, arguments).is_err(), "{action}");
    }
}
