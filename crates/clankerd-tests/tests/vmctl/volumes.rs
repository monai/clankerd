//! CLI: typed and shorthand mounts, explicit volume sizing/removal and the
//! `volume` subcommands. guestd is a local process, so these check
//! what the CLI hands the library and what lands on the host.

use super::common;

use std::path::{Path, PathBuf};
use std::process::Output;

use common::{command, guestd};

const MIB: u64 = 1 << 20;

struct Cli {
    dir: tempfile::TempDir,
    guestd: PathBuf,
}

impl Drop for Cli {
    fn drop(&mut self) {
        drop(common::cleanup_on_drop(self.dir.path(), &self.guestd));
    }
}

impl Cli {
    fn new() -> Self {
        Cli {
            dir: tempfile::Builder::new().prefix("vm").tempdir().unwrap(),
            guestd: guestd(),
        }
    }

    fn run(&self, args: &[&str]) -> Output {
        command(self.root(), &self.guestd, args)
            .current_dir(self.root())
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn root(&self) -> &Path {
        self.dir.path()
    }

    fn volume_file(&self, name: &str) -> PathBuf {
        self.root()
            .join("state/volumes")
            .join(name)
            .join("data.ext4")
    }
}

#[test]
fn volume_subcommands_create_and_remove() {
    let cli = Cli::new();
    cli.ok(&["volume", "create", "--size", "4M", "scratch"]);
    assert_eq!(
        std::fs::metadata(cli.volume_file("scratch")).unwrap().len(),
        4 * MIB
    );
    cli.ok(&["volume", "rm", "scratch"]);
    assert!(!cli.volume_file("scratch").exists());
    assert!(!cli.run(&["volume", "rm", "scratch"]).status.success());
}

#[test]
fn bind_semantics_can_be_selected_per_mount_and_replaced_on_update() {
    let cli = Cli::new();
    std::fs::create_dir(cli.root().join("proj")).unwrap();
    cli.ok(&[
        "create",
        "--name",
        "policies",
        "--mount",
        "type=bind,source=./proj,target=/complete,semantics=complete",
        "--mount",
        "type=bind,source=./proj,target=/simple,semantics=simplified",
        "img",
        "true",
    ]);
    let inspect = || -> serde_json::Value {
        serde_json::from_str(&cli.ok(&["inspect", "policies"])).unwrap()
    };
    let saved = inspect();
    assert_eq!(
        saved[0]["host_config"]["mounts"][0]["semantics"],
        "complete"
    );
    assert_eq!(
        saved[0]["host_config"]["mounts"][1]["semantics"],
        "simplified"
    );
    cli.ok(&[
        "update",
        "--mount-remove",
        "/complete",
        "--mount-add",
        "type=bind,source=./proj,target=/complete,readonly,semantics=simplified",
        "policies",
    ]);
    let updated = inspect();
    let mount = &updated[0]["host_config"]["mounts"][1];
    assert_eq!(mount["target"], "/complete");
    assert_eq!(mount["semantics"], "simplified");
    assert_eq!(mount["read_only"], true);
}

#[test]
fn malformed_or_unsupported_mount_flags_are_usage_errors() {
    let cli = Cli::new();
    for args in [
        &["create", "-v", "data", "img", "true"][..],
        &["create", "-v", "data:storage", "img", "true"],
        &["create", "-v", "data:/s:size=lots", "img", "true"],
        &["create", "-v", "data:/s:bogus", "img", "true"],
        &["create", "-v", "data:/storage:ro", "img", "true"],
        &["create", "--volume-size", "1G", "img", "true"],
    ] {
        let out = cli.run(args);
        assert_eq!(
            out.status.code(),
            Some(2),
            "{args:?}: {}",
            common::text(&out.stderr)
        );
    }
    for mount in [
        "type=volume,source,target=/storage",
        "type,source=data,target=/storage",
        "type=volume,source=data,target",
        "type=volume,source=,target=/storage",
        "type=volume,target=/storage",
        "type=volume,source=data",
        "type=volume,source=data,source=other,target=/storage",
        "type=volume,source=data,target=/storage,unknown=value",
        "type=bind,source=/tmp,target=/storage,readonly=maybe",
        "type=bind,source=/tmp,target=/storage,semantics=unknown",
        "type=bind,source=/tmp,target=/storage,semantics=",
        "type=bind,source=/tmp,target=/storage,semantics",
        "type=bind,source=/tmp,target=/storage,semantics=complete,semantics=simplified",
        "type=volume,source=data,target=/storage,readonly",
        "type=volume,source=data,target=/storage,readonly=false",
        "type=volume,source=data,target=/storage,semantics=complete",
        "type=volume,source=data,target=/storage,semantics=simplified",
    ] {
        let out = cli.run(&["create", "--mount", mount, "img", "true"]);
        assert_eq!(
            out.status.code(),
            Some(2),
            "{mount}: {}",
            common::text(&out.stderr)
        );
        assert!(out.stdout.is_empty());
    }
    let machines: serde_json::Value =
        serde_json::from_str(&cli.ok(&["machine", "ls", "--all", "--output", "json"])).unwrap();
    assert_eq!(machines, serde_json::json!([]));
}

#[test]
fn bind_spellings_resolve_paths_and_access_to_the_same_attachment() {
    let cli = Cli::new();
    std::fs::create_dir(cli.root().join("proj")).unwrap();
    std::fs::create_dir(cli.root().join("child")).unwrap();
    let absolute = cli.root().join("proj").canonicalize().unwrap();
    for (name, source, cwd, readonly, typed) in [
        (
            "dot",
            "./proj".to_owned(),
            cli.root().to_owned(),
            false,
            false,
        ),
        (
            "parent",
            "../proj".to_owned(),
            cli.root().join("child"),
            true,
            true,
        ),
        (
            "home",
            "~/proj".to_owned(),
            cli.root().to_owned(),
            true,
            false,
        ),
        (
            "absolute",
            absolute.display().to_string(),
            cli.root().to_owned(),
            false,
            true,
        ),
    ] {
        let value = if typed {
            format!("type=bind,source={source},target=/shared,readonly={readonly}")
        } else {
            format!("{source}:/shared:{}", if readonly { "ro" } else { "rw" })
        };
        let out = command(
            cli.root(),
            &cli.guestd,
            &[
                "create",
                "--name",
                name,
                if typed { "--mount" } else { "--volume" },
                &value,
                "img",
                "true",
            ],
        )
        .current_dir(&cwd)
        .env("HOME", cli.root())
        .output()
        .unwrap();
        assert!(
            out.status.success(),
            "{value}: {}",
            common::text(&out.stderr)
        );
        let info: serde_json::Value = serde_json::from_str(&cli.ok(&["inspect", name])).unwrap();
        assert_eq!(
            info[0]["host_config"]["mounts"],
            serde_json::json!([{"type":"bind","source":absolute,"target":"/shared","read_only":readonly,"semantics":"simplified"}])
        );
    }
}

#[test]
fn unreadable_machine_record_fails_listing_and_volume_removal_and_keeps_volume() {
    let cli = Cli::new();
    cli.ok(&["volume", "create", "--size", "1M", "data"]);
    cli.ok(&[
        "create",
        "--name",
        "damaged",
        "-v",
        "data:/storage",
        "img",
        "true",
    ]);
    let info: serde_json::Value = serde_json::from_str(&cli.ok(&["inspect", "damaged"])).unwrap();
    let record = cli
        .root()
        .join("state/machines")
        .join(info[0]["id"].as_str().unwrap())
        .join("config.json");
    std::fs::write(&record, "not json").unwrap();

    for args in [&["machine", "ls"][..], &["machine", "ls", "--all"][..]] {
        let out = cli.run(args);
        assert!(!out.status.success(), "{args:?} unexpectedly succeeded");
        let stderr = common::text(&out.stderr);
        assert!(stderr.contains("config.json"), "{args:?}: {stderr}");
    }

    let out = cli.run(&["volume", "rm", "data"]);
    assert!(!out.status.success());
    assert!(
        common::text(&out.stderr).contains("config.json"),
        "{}",
        common::text(&out.stderr)
    );
    assert!(cli.volume_file("data").exists());
    assert!(cli.run(&["volume", "inspect", "data"]).status.success());
}
