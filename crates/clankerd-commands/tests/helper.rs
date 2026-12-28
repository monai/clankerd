use clankerd_commands::helper::{
    helper_plist, in_use_names, installed_helper_path, installed_plist_path, parse_helper_version,
    status, uses_networking,
};
use libclankerd::channel::{
    CHANNEL, HELPER_LABEL, HELPER_LOG, HELPER_PROGRAM, ROGER_ROGER_BUNDLE_ID,
};
use libclankerd::{
    HostConfig, MachineConfig, MachineState, MachineStatus, MachineSummary, NetworkSelection,
};
use std::time::SystemTime;

fn summary(name: &str, status: MachineStatus, network: NetworkSelection) -> MachineSummary {
    MachineSummary {
        id: name.to_owned(),
        name: name.to_owned(),
        created: SystemTime::now(),
        config: MachineConfig::default(),
        host_config: HostConfig {
            network,
            ..Default::default()
        },
        image_id: String::new(),
        image_config: None,
        state: MachineState {
            status,
            exit_code: 0,
            error: String::new(),
            pid: None,
            started_at: None,
            finished_at: None,
        },
        network_status: None,
    }
}

#[test]
fn plist_names_channel_label_program_log_and_roger_roger() {
    let plist = helper_plist();
    assert!(
        plist.contains(&format!("<string>{HELPER_LABEL}</string>")),
        "{plist}"
    );
    assert!(
        plist.contains(&format!(
            "<string>/Library/PrivilegedHelperTools/{HELPER_PROGRAM}</string>"
        )),
        "{plist}"
    );
    assert!(
        plist.contains(&format!("<string>/var/log/{HELPER_LOG}</string>")),
        "{plist}"
    );
    assert!(
        plist.contains(&format!(
            "<key>AssociatedBundleIdentifiers</key>\n    <array>\n        <string>{ROGER_ROGER_BUNDLE_ID}</string>"
        )),
        "{plist}"
    );
    assert!(
        plist.contains(&format!("<key>{HELPER_LABEL}</key>")),
        "MachServices key missing: {plist}"
    );
}

#[test]
fn installed_paths_are_channel_specific() {
    let (helper, plist) = match CHANNEL {
        "stable" => (
            "/Library/PrivilegedHelperTools/clankerd-network",
            "/Library/LaunchDaemons/io.clankerd.network.plist",
        ),
        "dev" => (
            "/Library/PrivilegedHelperTools/clankerd-network-dev",
            "/Library/LaunchDaemons/io.clankerd.network.dev.plist",
        ),
        other => panic!("unexpected channel {other}"),
    };
    assert_eq!(installed_helper_path(), std::path::PathBuf::from(helper));
    assert_eq!(installed_plist_path(), std::path::PathBuf::from(plist));
}

#[test]
fn only_running_machines_with_a_network_block_install() {
    assert!(uses_networking(
        MachineStatus::Running,
        &NetworkSelection::Reference("default".into())
    ));
    assert!(uses_networking(
        MachineStatus::Running,
        &NetworkSelection::Default
    ));
    assert!(!uses_networking(
        MachineStatus::Running,
        &NetworkSelection::None
    ));
    assert!(!uses_networking(
        MachineStatus::Exited,
        &NetworkSelection::Reference("default".into())
    ));
    assert!(!uses_networking(
        MachineStatus::Created,
        &NetworkSelection::Reference("default".into())
    ));

    let machines = vec![
        summary(
            "n1",
            MachineStatus::Running,
            NetworkSelection::Reference("default".into()),
        ),
        summary("no-net", MachineStatus::Running, NetworkSelection::None),
        summary(
            "stopped",
            MachineStatus::Exited,
            NetworkSelection::Reference("x".into()),
        ),
    ];
    assert_eq!(in_use_names(&machines), ["n1"]);
}

#[test]
fn status_reports_this_binary_and_exactly_the_five_fields() {
    let status = status().expect("helper status");
    assert_eq!(status.version, env!("CARGO_PKG_VERSION"));
    assert_eq!(
        status.matches,
        status.installed_version.as_deref() == Some(status.version.as_str())
    );
    let value = serde_json::to_value(&status).unwrap();
    let mut keys: Vec<&str> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "installed",
            "installed_version",
            "matches",
            "running",
            "version"
        ]
    );
}

#[test]
fn parse_helper_version_reads_the_version_token() {
    assert_eq!(
        parse_helper_version("clankerd-network 0.1.0 (dev)\n"),
        Some("0.1.0".to_owned())
    );
    assert_eq!(parse_helper_version(""), None);
    assert_eq!(parse_helper_version("clankerd-network\n"), None);
}
