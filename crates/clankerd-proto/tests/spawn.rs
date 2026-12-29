//! The serialized host/helper protocol, independent of VM lifecycle fixtures.
use clankerd_proto::spawn::SpawnSpec;
use serde_json::{Value, json};
use std::path::PathBuf;

#[test]
fn volume_disks_decode_as_an_ordered_collection_that_may_be_absent() {
    for (disks, expected) in [
        (Value::Null, vec![]),
        (
            json!(["/example/first.ext4", "/example/second.ext4"]),
            vec!["/example/first.ext4", "/example/second.ext4"],
        ),
    ] {
        let mut input = json!({
            "boot_dir": "/example/boot", "console_log": "/example/console",
            "exit_file": "/example/exit", "vsock_socket": "/example/guest.sock",
            "host_socket": "/example/host.sock", "cpus": 1, "memory_mib": 128,
        });
        if !disks.is_null() {
            input["volume_disks"] = disks;
        }
        let spec: SpawnSpec = serde_json::from_value(input).unwrap();
        let expected: Vec<PathBuf> = expected.into_iter().map(PathBuf::from).collect();
        assert_eq!(spec.volume_disks, expected);
    }
}
