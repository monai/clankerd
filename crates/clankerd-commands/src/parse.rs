//! Value normalization shared by command definitions.
use libclankerd::{BindSemantics, Mount, SocketBinding};
use std::path::{Component, PathBuf};

pub fn size(s: &str) -> Result<u64, String> {
    libclankerd::parse_size(s).map_err(|e| e.to_string())
}
pub fn guest_mount_target(s: &str) -> Result<PathBuf, String> {
    endpoint_path(s, "guest mount target")
}

pub fn guest_socket_path(s: &str) -> Result<PathBuf, String> {
    endpoint_path(s, "guest socket path")
}

fn endpoint_path(s: &str, endpoint: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(s);
    if !path.is_absolute()
        || !path.components().any(|c| matches!(c, Component::Normal(_)))
        || s.split('/').any(|p| p == "." || p == "..")
        || path
            .components()
            .any(|c| !matches!(c, Component::RootDir | Component::Normal(_)))
    {
        return Err(format!(
            "{endpoint} must be absolute, non-root, without . or .. components"
        ));
    }
    Ok(path)
}
fn mount(kind: &str, source: &str, target: &str, readonly: bool) -> Result<Mount, String> {
    let target = guest_mount_target(target)?;
    if source.is_empty() {
        return Err("mount source cannot be empty".into());
    }
    match kind {
        "bind" => {
            let expanded = if let Some(rest) = source.strip_prefix("~/") {
                PathBuf::from(std::env::var_os("HOME").ok_or("HOME is required for ~/ paths")?)
                    .join(rest)
            } else {
                PathBuf::from(source)
            };
            let absolute = std::path::absolute(expanded).map_err(|e| e.to_string())?;
            let source = absolute.canonicalize().unwrap_or(absolute);
            Ok(Mount::Bind {
                source,
                target,
                read_only: readonly,
                semantics: Default::default(),
            })
        }
        "volume" if readonly => Err("read-only named-volume attachments are not supported".into()),
        "volume" => Ok(Mount::volume(source, target)),
        _ => Err("mount type must be bind or volume".into()),
    }
}
pub fn parse_mount(s: &str) -> Result<Mount, String> {
    let parts: Vec<_> = s.split(':').collect();
    let (source, target, readonly) =
        match parts.as_slice() {
            [s, t] | [s, t, "rw"] => (*s, *t, false),
            [s, t, "ro"] => (*s, *t, true),
            _ => return Err(
                "expected SOURCE:/GUEST[:ro|rw]; create sized volumes with volume create --size"
                    .into(),
            ),
        };
    let kind = if source.starts_with('/')
        || source.starts_with("./")
        || source.starts_with("../")
        || source.starts_with("~/")
    {
        "bind"
    } else {
        "volume"
    };
    mount(kind, source, target, readonly)
}
fn fields(s: &str) -> Result<std::collections::BTreeMap<&str, &str>, String> {
    let mut fields = std::collections::BTreeMap::new();
    for field in s.split(',') {
        let (key, value) = match field.split_once('=') {
            Some(pair) => pair,
            None if field == "readonly" => (field, "true"),
            None => return Err(format!("field {field} requires a value")),
        };
        if fields.insert(key, value).is_some() {
            return Err(format!("repeated field {key}"));
        }
    }
    Ok(fields)
}
pub fn typed_mount(s: &str) -> Result<Mount, String> {
    let mut f = fields(s)?;
    let kind = f.remove("type").ok_or("mount requires type")?;
    let source = f.remove("source").ok_or("mount requires source")?;
    let target = f.remove("target").ok_or("mount requires target")?;
    let semantics = match f.remove("semantics") {
        Some(_) if kind != "bind" => {
            return Err("semantics is only supported for bind mounts".into());
        }
        None | Some("simplified") => BindSemantics::Simplified,
        Some("complete") => BindSemantics::Complete,
        Some(_) => return Err("semantics must be simplified or complete".into()),
    };
    let readonly = match f.remove("readonly") {
        Some(_) if kind == "volume" => {
            return Err(
                "read-only named-volume attachments are not supported (readonly is bind-only)"
                    .into(),
            );
        }
        None | Some("false") => false,
        Some("true") => true,
        _ => return Err("readonly must be true or false".into()),
    };
    if !f.is_empty() {
        return Err(format!("unknown mount fields: {:?}", f.keys()));
    }
    mount(kind, source, target, readonly).map(|m| m.with_semantics(semantics))
}
pub fn socket(s: &str) -> Result<SocketBinding, String> {
    let mut f = fields(s)?;
    let host_path = endpoint_path(
        f.remove("host").ok_or("socket requires host=/HOST")?,
        "host socket path",
    )?;
    let guest_path = guest_socket_path(f.remove("guest").ok_or("socket requires guest=/GUEST")?)?;
    if !f.is_empty() {
        return Err("unknown socket fields".into());
    }
    Ok(SocketBinding {
        host_path,
        guest_path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guest_paths_reject_root_aliases_and_dot_components() {
        for path in [
            "/",
            "//",
            "///",
            "",
            "relative",
            "/./",
            "/data/.",
            "/data/../other",
        ] {
            assert!(guest_mount_target(path).is_err(), "accepted {path:?}");
        }
        for path in ["/data", "//data", "/data/", "/data//nested"] {
            assert_eq!(guest_mount_target(path).unwrap(), PathBuf::from(path));
        }
    }
}
