//! Seam A: `MachineHandle::update` refuses immutable fields and lists them.

use super::common;

use common::*;
use libclankerd::{ErrorKind, HostConfig};

#[test]
fn update_rejects_immutable_fields_and_lists_them() {
    let env = Env::new();
    let engine = env.engine();
    let m = create(&engine, "fixed", "exit 0");
    let info = m.inspect().unwrap();

    let mut config = info.config.clone();
    config.image = "other:latest".into();
    config.cmd = vec!["true".into()];
    let host = HostConfig {
        cpus: Some(8),
        ..Default::default()
    };
    let err = m.update(&config, host).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidParameter);
    assert!(err.message().contains("image"), "{err}");
    assert!(err.message().contains("cmd"), "{err}");
    assert!(!err.message().contains("entrypoint"), "{err}");
    assert_eq!(m.inspect().unwrap().host_config, info.host_config);
}
