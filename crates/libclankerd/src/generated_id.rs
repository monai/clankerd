use std::io::Read;

use crate::error::{Error, Result};

pub(crate) fn generate() -> Result<String> {
    let mut bytes = [0u8; 32];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(crate::digest::hex(&bytes))
}

pub fn short_generated_id(id: &str) -> &str {
    id.get(..12).unwrap_or(id)
}

pub(crate) fn is_full(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

pub(crate) fn resolve<T>(
    records: impl IntoIterator<Item = Result<T>>,
    key: &str,
    entity: &str,
    identity: impl Fn(&T) -> (&str, &str),
) -> Result<T> {
    let mut named = None;
    let mut prefix = None;
    let mut ambiguous = false;
    if !key.is_empty() {
        let can_be_full_id = is_full(key);
        for record in records {
            let record = record?;
            let (id, name) = identity(&record);
            if id == key || (!can_be_full_id && name == key) {
                return Ok(record);
            }
            if name == key {
                named = Some(record);
            } else if id.starts_with(key) {
                ambiguous |= prefix.is_some();
                prefix = Some(record);
            }
        }
    }
    if let Some(record) = named {
        return Ok(record);
    }
    if ambiguous {
        return Err(Error::invalid_parameter(format!(
            "multiple {entity}s match id prefix {key}"
        )));
    }
    prefix.ok_or_else(|| Error::not_found(format!("no such {entity}: {key}")))
}
