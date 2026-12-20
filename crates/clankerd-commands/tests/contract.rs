use clankerd_commands::{Command, MachineCommand, parse_command};
use serde_json::{Value, json};

fn parse(resource: &str, action: &str, arguments: &Value) -> Result<Command, String> {
    parse_command(resource, action, arguments.as_object().unwrap())
}

#[test]
fn parses_configuration_and_preserves_guest_argv() {
    let Command::Machine(machine) = parse(
        "machine",
        "create",
        &json!({
            "image": "example",
            "name": "sample",
            "cpus": 2,
            "memory": "512M",
            "env": ["KEY=value", "OTHER=two"],
            "mount": ["type=volume,source=first,target=/first"],
            "volume": ["data:/data:rw"],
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
    assert_eq!(create.mount[0].target(), std::path::Path::new("/first"));
    assert_eq!(create.mount[1].target(), std::path::Path::new("/data"));
    assert_eq!(create.cmd, ["--guest-command", "--", "--name", ""]);
}

#[test]
fn rejects_arguments_outside_the_shared_contract() {
    for (action, arguments) in [
        ("create", json!({"image": "example", "cpus": 0})),
        ("create", json!({"image": "example", "unexpected": true})),
        (
            "create",
            json!({"image": "example", "network": "test", "bridge_interface": "en0"}),
        ),
        ("create", json!({"image": "example", "memory": null})),
        ("create", json!({"image": "example", "cpus": "2"})),
        ("run", json!({"image": "example", "detach": "true"})),
        ("rm", json!({"machines": [], "force": false})),
        ("create", json!({"name": "missing-image", "cmd": ["true"]})),
        ("update", json!({"machines": ["sample"]})),
        ("exec", json!({"machine": "sample"})),
        ("exec", json!({"machine": "sample", "cmd": []})),
        ("run", json!({"image": "example", "restart": "always"})),
    ] {
        if parse("machine", action, &arguments).is_ok() {
            panic!("expected machine {action} to reject {arguments}, got a command");
        }
    }
}

#[test]
fn selects_json_diagnostics_in_action_option_scope() {
    for (argv, json) in [
        (&["vmctl", "machine", "stop", "--output=json"][..], true),
        (
            &["vmctl", "machine", "stop", "sample", "--output=json"][..],
            false,
        ),
        (&["vmctl", "--output=json", "machine", "stop"][..], false),
        (&["vmctl", "machine", "--output=json", "stop"][..], false),
        (&["vmctl", "exec", "--output=json"][..], false),
        (
            &["vmctl", "create", "--name", "--output=json", "alpine"][..],
            true,
        ),
        (
            &["vmctl", "create", "-e", "--output=json", "alpine"][..],
            true,
        ),
        (
            &["vmctl", "create", "--name", "--", "--output=json"][..],
            false,
        ),
    ] {
        let Err(error) = clankerd_commands::parse_invocation(argv.iter().map(Into::into).collect())
        else {
            panic!("expected parse error for {argv:?}");
        };
        assert_eq!(error.json, json, "{argv:?}");
    }
}
