use crate::contract::{Contract, Kind};
use crate::overlay::{InspectorDetail, InspectorField, InspectorFormat, Overlay};
use crate::swift::{HEADER, camel, literal};
use std::collections::BTreeSet;
use std::fmt::Write;

struct Root {
    name: &'static str,
    enum_name: &'static str,
    record: &'static str,
    base: &'static str,
    drops_group: bool,
}

const ROOTS: [Root; 4] = [
    Root {
        name: "machine",
        enum_name: "MachineInspector",
        record: "MachineRecord",
        base: "record.summary",
        drops_group: true,
    },
    Root {
        name: "network",
        enum_name: "NetworkInspector",
        record: "VirtualNetworkRecord",
        base: "record",
        drops_group: false,
    },
    Root {
        name: "volume",
        enum_name: "VolumeInspector",
        record: "VolumeRecord",
        base: "record",
        drops_group: false,
    },
    Root {
        name: "image",
        enum_name: "ImageInspector",
        record: "OciImageRecord",
        base: "record",
        drops_group: false,
    },
];

fn root_of(path: &str) -> Option<&'static Root> {
    let first = path.split('.').next();
    ROOTS.iter().find(|root| Some(root.name) == first)
}

fn path(field: &InspectorField) -> &str {
    field.path().strip_prefix("result.").unwrap_or(field.path())
}

fn detail(field: &InspectorField) -> Option<&InspectorDetail> {
    match field {
        InspectorField::Path(_) => None,
        InspectorField::Detail(detail) => Some(detail),
    }
}

fn id(root: &Root, path: &str) -> String {
    let segments: Vec<&str> = path.split('.').skip(1).collect();
    if segments.len() == 1 || !root.drops_group {
        segments.join(".")
    } else {
        segments[1..].join(".")
    }
}

fn humanize(id: &str) -> String {
    let words: Vec<&str> = id
        .split(['_', '.'])
        .map(|word| match word {
            "ipv4" => "IPv4",
            "ipv6" => "IPv6",
            "id" => "ID",
            "pid" => "PID",
            "cpus" => "CPUs",
            "tty" => "TTY",
            "cmd" => "Command",
            other => other,
        })
        .collect();
    let text = words.join(" ");
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().collect::<String>() + chars.as_str())
        .unwrap_or_default()
}

fn is_list(kind: Kind, format: Option<InspectorFormat>) -> bool {
    use InspectorFormat::{Mount, Route, Socket, Subnet};
    match kind {
        Kind::StringList => format.is_none(),
        Kind::Other => matches!(format, Some(Mount | Socket | Route | Subnet)),
        _ => false,
    }
}

pub fn errors(contract: &Contract, overlay: &Overlay) -> Vec<String> {
    let mut errors = Vec::new();
    let mut section_ids = BTreeSet::new();
    for section in &overlay.inspector {
        if !section_ids.insert(section.id()) {
            errors.push(format!(
                "inspector section `{}` repeats the section id `{}`: give one an `id`",
                section.section,
                section.id()
            ));
        }
    }
    let mut ids = BTreeSet::new();
    for field in overlay.inspector.iter().flat_map(|section| &section.fields) {
        let path = path(field);
        let Some(node) = contract.results.get(path) else {
            errors.push(crate::unknown(field.path(), "result field"));
            continue;
        };
        let Some(root) = root_of(path) else {
            errors.push(format!(
                "inspector field `{}` has no record to read from",
                field.path()
            ));
            continue;
        };
        let format = detail(field).and_then(|detail| detail.format);
        for status in detail(field)
            .and_then(|d| d.statuses.as_ref())
            .into_iter()
            .flatten()
        {
            if !libclankerd::MachineStatus::ALL
                .iter()
                .any(|known| known.to_string() == *status)
            {
                errors.push(crate::unknown(
                    &format!("field status {status}"),
                    "machine status",
                ));
            }
        }
        if node.kind == Kind::Object {
            errors.push(format!(
                "inspector field `{}` is an object: list its fields",
                field.path()
            ));
        } else if node.kind == Kind::Other && format.is_none() {
            errors.push(format!(
                "inspector field `{}` needs a `format`",
                field.path()
            ));
        }
        if !ids.insert((root.name, id(root, path))) {
            errors.push(format!(
                "inspector field `{}` repeats the row id `{}`",
                field.path(),
                id(root, path)
            ));
        }
    }
    errors
}

fn values(contract: &Contract, root: &Root, path: &str, format: Option<InspectorFormat>) -> String {
    let segments: Vec<&str> = path.split('.').skip(1).collect();
    let mut expression = if root.name == "machine" && segments[0] == "workload" {
        "record".to_owned()
    } else {
        root.base.to_owned()
    };
    let mut optional = false;
    let mut chained = false;
    let mut prefix = root.name.to_owned();
    for segment in &segments {
        prefix = format!("{prefix}.{segment}");
        let _ = write!(
            expression,
            "{}{}",
            if chained { "?." } else { "." },
            camel(segment)
        );
        chained = contract.results[&prefix].nullable;
        optional |= chained;
    }
    let kind = contract.results[path].kind;
    let render = |value: &str| -> String {
        use InspectorFormat::{
            Bytes, Command, Count, Mount, NetworkMode, Route, Socket, StatusWord, Subnet, Time,
            Workload,
        };
        match (kind, format) {
            (Kind::Integer, Some(Bytes)) => format!("Format.bytes({value})"),
            (Kind::Integer, Some(Time)) => format!("Format.time({value})"),
            (Kind::Integer, _) => format!("String({value})"),
            (Kind::Bool, _) => format!("({value} ? \"yes\" : \"no\")"),
            (Kind::String, Some(NetworkMode)) => "Format.networkMode(record)".to_owned(),
            (Kind::String, Some(StatusWord)) => "Format.statusWord(record)".to_owned(),
            (Kind::Other, Some(Workload)) => format!("Format.workload({value})"),
            (Kind::Other, Some(Mount)) => format!("Format.mount({value})"),
            (Kind::Other, Some(Socket)) => format!("Format.socket({value})"),
            (Kind::Other, Some(Route)) => format!("Format.route({value})"),
            (Kind::Other, Some(Subnet)) => format!("Format.subnet({value})"),
            (Kind::Other, Some(Count)) => format!("String({value}.count)"),
            (Kind::StringList, Some(Command)) => format!("{value}.joined(separator: \" \")"),
            _ => value.to_owned(),
        }
    };
    let element = render("$0");
    match (is_list(kind, format), optional) {
        (true, false) if element == "$0" => expression,
        (true, false) => format!("{expression}.map {{ {element} }}"),
        (true, true) if element == "$0" => format!("{expression} ?? []"),
        (true, true) => format!("({expression} ?? []).map {{ {element} }}"),
        (false, false) => format!("[{}]", render(&expression)),
        (false, true) => format!("({expression}).map {{ [{element}] }} ?? []"),
    }
}

pub fn generate(contract: &Contract, overlay: &Overlay) -> String {
    let mut out = String::from(HEADER);
    out.push_str("\nimport ClankerdFFI\n");
    for root in &ROOTS {
        generate_root(&mut out, contract, overlay, root);
    }
    out
}

fn generate_root(out: &mut String, contract: &Contract, overlay: &Overlay, root: &Root) {
    let _ = write!(
        out,
        "\nenum {} {{\n    static func sections(for record: {}) -> [InspectorSection] {{\n        [\n",
        root.enum_name, root.record
    );
    for section in &overlay.inspector {
        let fields: Vec<&InspectorField> = section
            .fields
            .iter()
            .filter(|field| root_of(path(field)).is_some_and(|found| found.name == root.name))
            .collect();
        if fields.is_empty() {
            continue;
        }
        let _ = writeln!(
            out,
            "            InspectorSection(id: {}, title: {}, rows: [",
            literal(&section.id()),
            literal(&section.section)
        );
        for field in fields {
            let path = path(field);
            let detail = detail(field);
            let format = detail.and_then(|detail| detail.format);
            let id = id(root, path);
            let label = detail
                .and_then(|detail| detail.label.clone())
                .unwrap_or_else(|| humanize(&id));
            if let Some(statuses) = detail.and_then(|detail| detail.statuses.as_ref()) {
                let statuses: Vec<String> = statuses.iter().map(|s| literal(s)).collect();
                let _ = write!(
                    out,
                    "                [{}].contains(record.summary.state.status) ? ",
                    statuses.join(", ")
                );
            } else {
                out.push_str("                ");
            }
            let _ = write!(
                out,
                "InspectorRow.rows(id: {}, label: {}, values: {}",
                literal(&id),
                literal(&label),
                values(contract, root, path, format)
            );
            if is_list(contract.results[path].kind, format) {
                out.push_str(", indexed: true");
            }
            if detail.is_some_and(|detail| detail.copy) {
                out.push_str(", copyable: true");
            }
            if let Some(empty) = detail.and_then(|detail| detail.empty.as_ref()) {
                let _ = write!(out, ", empty: {}", literal(empty));
            }
            out.push(')');
            if detail.is_some_and(|detail| detail.statuses.is_some()) {
                out.push_str(" : []");
            }
            out.push_str(",\n");
        }
        out.push_str("            ].flatMap { $0 }),\n");
    }
    out.push_str("        ]\n    }\n}\n");
}
