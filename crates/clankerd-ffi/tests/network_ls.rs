use clankerd_commands::{Command, EngineOptions, VirtualNetworkCommand, execute};
use clankerd_ffi::{BridgeEngineOptions, NetworkLsArgs, engine_open};
use libclankerd::VirtualNetworkMode;

#[test]
fn network_ls_lists_networks_created_through_the_engine() {
    let dir = tempfile::tempdir().expect("temp state dir");
    let fake_vmspawn = test_support::built_fake_vmspawn();
    // SAFETY: this test binary runs a single test.
    unsafe {
        std::env::set_var("CLANKERD_STATE_DIR", dir.path());
        std::env::set_var("CLANKERD_INTERNAL_FAKE_HYPERVISOR", "1");
        std::env::set_var("CLANKERD_INTERNAL_VMSPAWN", &fake_vmspawn);
        std::env::remove_var("CLANKERD_RUNTIME_DIR");
        std::env::remove_var("CLANKERD_CACHE_DIR");
    }
    let bridge = engine_open(BridgeEngineOptions::default()).expect("engine open");
    assert!(
        bridge
            .network_ls(NetworkLsArgs::default())
            .expect("fresh network ls")
            .is_empty(),
        "fresh state must list no networks"
    );
    let engine = libclankerd::Engine::new(
        EngineOptions::from_env()
            .config(false)
            .expect("engine config"),
    )
    .expect("engine");
    for name in ["a1", "a2"] {
        let result = execute(
            || Ok(engine.clone()),
            Command::Network(VirtualNetworkCommand::Create {
                name: name.to_owned(),
                mode: VirtualNetworkMode::Shared,
                bridge_interface: None,
                subnet: Vec::new(),
            }),
        )
        .expect("create network");
        assert!(matches!(
            result,
            clankerd_commands::CommandResult::Operations(_)
        ));
    }
    let mut names: Vec<_> = bridge
        .network_ls(NetworkLsArgs::default())
        .expect("network ls after creates")
        .into_iter()
        .map(|record| {
            assert!(!record.id.is_empty());
            assert_eq!(record.mode, "shared");
            record.name
        })
        .collect();
    names.sort();
    assert_eq!(names, ["a1", "a2"]);
}
