use crate::libclankerd::common;
use crate::libclankerd::images::image_config;

use std::sync::Arc;

use common::registry::{Registry, layer};
use common::{
    Env, debugfs, e2fsck_clean, guest_management_environment, guestd_path,
    internal_hypervisor_guestd_vmm, vmspawn_path,
};
use libclankerd::{Engine, HostConfig, ROOT_DISK, VmspawnPopulator};

/// Seam B end to end: the real population (guestd formats, mounts and unpacks)
/// behind `Engine::create`, then the clone every machine boots from.
#[test]
fn root_disk_of_a_machine_is_a_clean_ext4_holding_the_image() {
    test_support::require_superuser("test-end-to-end-superuser");
    let env = Env::new();
    let registry = Registry::start();
    registry.push(
        "test/app",
        "v1",
        &[layer(&[
            ("etc/motd", b"hello\n"),
            ("usr/bin/tool", b"#!/bin/sh\n"),
        ])],
    );
    let mut cfg = env.config(internal_hypervisor_guestd_vmm());
    cfg.cache_dir = Some(env.root().join("cache"));
    cfg.populator = Some(Arc::new(
        VmspawnPopulator::new(vmspawn_path(), guest_management_environment())
            .internal_hypervisor_guestd(guestd_path()),
    ));
    cfg.insecure_registries = vec![registry.addr.clone()];
    let engine = Engine::new(cfg).unwrap();

    let reference = format!("{}/test/app:v1", registry.addr);
    let a = engine
        .create(Some("a"), image_config(&reference), HostConfig::default())
        .unwrap();
    let b = engine
        .create(Some("b"), image_config(&reference), HostConfig::default())
        .unwrap();

    let state = env.root().join("state/machines");
    for m in [&a, &b] {
        let disk = state.join(m.id()).join(ROOT_DISK);
        e2fsck_clean(&disk);
        let stat = debugfs(&disk, "stat /etc/motd");
        assert!(stat.contains("Size: 6"), "{stat}");
        assert!(stat.contains("User:     0   Group:     0"), "{stat}");
    }
    let bases: Vec<_> = std::fs::read_dir(env.root().join("cache/bases"))
        .unwrap()
        .collect();
    assert_eq!(bases.len(), 1);
}
