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
    // Omitting the network is not an explicit "none".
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

#[test]
fn stop_uses_the_timeout_after_the_machine_name() {
    use clankerd_commands::{Invocation, parse_invocation};

    let argv = ["vmctl", "machine", "stop", "demo", "--time", "5"];
    let Invocation::Execute {
        command: Command::Machine(machine),
        ..
    } = parse_invocation(argv.iter().map(Into::into).collect()).unwrap()
    else {
        panic!("expected a machine command for {argv:?}");
    };
    let MachineCommand::Stop { time, machines } = *machine else {
        panic!("expected stop for {argv:?}");
    };
    assert_eq!(time, 5, "{argv:?}");
    assert_eq!(machines, ["demo"], "{argv:?}");
}

#[test]
fn network_create_accepts_bridged_mode_with_a_bridge_interface() {
    let command = parse_command(
        "network",
        "create",
        &json!({"name": "lan", "mode": "bridged", "bridge_interface": "en0"})
            .as_object()
            .unwrap()
            .clone(),
    )
    .unwrap();
    let Command::Network(clankerd_commands::VirtualNetworkCommand::Create {
        name,
        mode,
        bridge_interface,
        ipv4,
        ipv6,
        subnet,
    }) = command
    else {
        panic!("expected network create");
    };
    assert_eq!(name, "lan");
    assert_eq!(mode, libclankerd::VirtualNetworkMode::Bridged);
    assert_eq!(bridge_interface.as_deref(), Some("en0"));
    assert!(!ipv4 && !ipv6);
    assert!(subnet.is_empty());
    // Family switches take only `true`, and `--subnet` is an array of
    // CIDRs for either family.
    assert!(
        parse_command(
            "network",
            "create",
            &json!({"name": "v4", "ipv4": false})
                .as_object()
                .unwrap()
                .clone(),
        )
        .is_err()
    );
    assert!(
        parse_command(
            "network",
            "create",
            &json!({"name": "v6", "ipv6": false})
                .as_object()
                .unwrap()
                .clone(),
        )
        .is_err()
    );
    let Command::Network(clankerd_commands::VirtualNetworkCommand::Create {
        ipv4,
        ipv6,
        subnet,
        ..
    }) = parse_command(
        "network",
        "create",
        &json!({"name": "dual", "ipv4": true, "subnet": ["192.168.109.0/24", "fd42:1::/64"]})
            .as_object()
            .unwrap()
            .clone(),
    )
    .unwrap()
    else {
        panic!("expected network create with families");
    };
    assert!(ipv4 && !ipv6);
    assert_eq!(subnet.len(), 2);
    // Machines no longer take a bridge interface.
    assert!(
        parse_machine(
            "create",
            &json!({"image": "example", "bridge_interface": "en0"})
        )
        .is_err()
    );
}
