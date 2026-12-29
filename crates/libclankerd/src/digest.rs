//! Hex and `sha256:` digest helpers shared by images, root disks and downloads.

/// Lowercase hex of `bytes`.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The hex part of `sha256:<hex>` (an id without the prefix is returned as is).
pub(crate) fn hex_of(id: &str) -> &str {
    id.strip_prefix("sha256:").unwrap_or(id)
}
