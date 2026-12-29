use super::InternalFakePopulator;
use crate::BaseDiskPopulator;
use std::path::Path;

fn build_tar(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for (name, contents) in entries {
        let mut header = tar::Header::new_ustar();
        header.set_entry_type(tar::EntryType::Regular);
        header.set_size(contents.len() as u64);
        header.set_mode(0o644);
        header.set_uid(0);
        header.set_gid(0);
        header.set_mtime(0);
        builder
            .append_data(&mut header, Path::new(name), contents.as_bytes())
            .unwrap();
    }
    builder.into_inner().unwrap()
}

// Replaces pulling an image with case-clashing paths and reading the error.
#[test]
fn internal_fake_populator_rejects_case_clashes_naming_both() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base.ext4");
    std::fs::File::create(&base).unwrap();
    let err = InternalFakePopulator::new()
        .populate(
            &base,
            1 << 30,
            &mut build_tar(&[("Foo", "a"), ("foo", "b")]).as_slice(),
        )
        .unwrap_err();
    assert!(err.message().contains("Foo"), "{}", err.message());
    assert!(err.message().contains("foo"), "{}", err.message());
}
