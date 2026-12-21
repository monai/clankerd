use clankerd_commands::{Command, MachineCommand, parse_command};
use serde_json::{Value, json};

fn parse_machine(action: &str, arguments: &Value) -> Result<Command, String> {
    parse_command("machine", action, arguments.as_object().unwrap())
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
fn management_options_can_follow_operands() {
    use clankerd_commands::{Invocation, parse_invocation, results::Output};

    for argv in [
        &["vmctl", "stop", "--time", "5", "demo", "--output=json"][..],
        &[
            "vmctl",
            "machine",
            "stop",
            "demo",
            "--time",
            "5",
            "--output=json",
        ][..],
    ] {
        let Invocation::Execute {
            command: Command::Machine(machine),
            output: Output::Json,
            ..
        } = parse_invocation(argv.iter().map(Into::into).collect()).unwrap()
        else {
            panic!("expected JSON machine operation for {argv:?}");
        };
        let MachineCommand::Stop { time, machines } = *machine else {
            panic!("expected stop for {argv:?}");
        };
        assert_eq!(time, 5, "{argv:?}");
        assert_eq!(machines, ["demo"], "{argv:?}");
    }
}
