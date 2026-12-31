mod contract;
mod inspector;
mod overlay;
mod swift;
#[cfg(test)]
mod tests;

use contract::Contract;
use libclankerd::ErrorKind;
use overlay::{ContextItem, Derived, Overlay};
use serde_json::Value;

pub fn generate(contract: &Value, overlay: &str) -> Result<Vec<(String, String)>, String> {
    let overlay: Overlay = toml::from_str(overlay).map_err(|error| format!("overlay: {error}"))?;
    let contract = Contract::read(contract)?;
    let errors = check(&contract, &overlay);
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    Ok(vec![
        (
            "Arguments.swift".to_owned(),
            swift::arguments(&contract, &overlay),
        ),
        ("Forms.swift".to_owned(), swift::forms(&contract, &overlay)),
        (
            "Inspector.swift".to_owned(),
            inspector::generate(&contract, &overlay),
        ),
        ("Pages.swift".to_owned(), swift::pages(&contract, &overlay)),
        ("Menus.swift".to_owned(), swift::menus(&overlay)),
    ])
}

pub fn check_hand_written(
    contract: &Value,
    overlay: &str,
    sources: &[(String, String)],
) -> Result<(), String> {
    let overlay: Overlay = toml::from_str(overlay).map_err(|error| format!("overlay: {error}"))?;
    let contract = Contract::read(contract)?;
    let mut names: Vec<String> = Vec::new();
    for (action, entry) in &contract.actions {
        names.extend(action.rsplit('.').next().map(str::to_owned));
        names.extend(entry.arguments.iter().cloned());
    }
    for page in &overlay.pages {
        names.push(page.title.clone());
        names.extend(page.columns.iter().map(|column| column.label.clone()));
    }
    for menu in &overlay.menus {
        names.extend(menu.items.iter().filter_map(|item| item.label.clone()));
    }
    let mut found = Vec::new();
    for (file, source) in sources {
        for (number, line) in source.lines().enumerate() {
            for name in &names {
                if line.contains(&format!("\"{}\"", swift::escape(name))) {
                    found.push(format!(
                        "{file}:{}: hand-written Swift repeats the generated name \"{name}\"",
                        number + 1
                    ));
                }
            }
        }
    }
    found.sort();
    found.dedup();
    if found.is_empty() {
        Ok(())
    } else {
        Err(found.join("\n"))
    }
}

fn covers(key: &str, path: &str) -> bool {
    path == key
        || path
            .strip_prefix(key)
            .is_some_and(|rest| rest.starts_with('.'))
}

fn check(contract: &Contract, overlay: &Overlay) -> Vec<String> {
    let mut errors = Vec::new();
    let argument = |name: &str| {
        name.rsplit_once('.').is_some_and(|(action, argument)| {
            contract
                .actions
                .get(action)
                .is_some_and(|a| a.arguments.iter().any(|x| x == argument))
        })
    };
    let result = |name: &str| {
        name.strip_prefix("result.")
            .is_some_and(|path| contract.results.contains_key(path))
    };
    let mut placed_results: Vec<String> = overlay
        .inspector
        .iter()
        .flat_map(|section| &section.fields)
        .map(|field| {
            field
                .path()
                .strip_prefix("result.")
                .unwrap_or(field.path())
                .to_owned()
        })
        .collect();
    let mut placed_actions: Vec<&str> = Vec::new();
    let mut placed_resources: Vec<&str> = Vec::new();

    for page in &overlay.pages {
        for column in &page.columns {
            let sources = [
                column.field.is_some(),
                column.argument.is_some(),
                column.derived.is_some(),
            ];
            let fits = if page.list.is_some() {
                column.argument.is_none()
            } else {
                column.field.is_none()
            };
            if sources.iter().filter(|set| **set).count() != 1 || !fits {
                errors.push(format!(
                    "column `{}.{}` needs exactly one of {}",
                    page.id,
                    column.id,
                    if page.list.is_some() {
                        "field, derived (the page has a list)"
                    } else {
                        "argument (the page has no list)"
                    }
                ));
            }
            if page.list.is_some() && column.derived == Some(Derived::StartsAfterCreating) {
                errors.push(format!(
                    "column `{}.{}` is derived from a template, but the page has a list",
                    page.id, column.id
                ));
            }
            if let Some(name) = &column.argument
                && !argument(name)
            {
                errors.push(unknown(name, "argument"));
            }
        }
        let Some(list) = &page.list else {
            continue;
        };
        let Some(action) = contract.actions.get(list) else {
            errors.push(unknown(list, "action"));
            continue;
        };
        match &page.key {
            Some(key) => {
                let path = format!("{}.{key}", action.schema.clone().unwrap_or_default());
                if contract.results.contains_key(&path) {
                    placed_results.push(path);
                } else {
                    errors.push(unknown(&format!("result.{path}"), "result field"));
                }
            }
            None => errors.push(format!("page `{}` needs a `key` field", page.id)),
        }
        placed_actions.push(list);
        placed_resources.extend(list.split('.').next());
        for name in page.args.keys() {
            if !action.arguments.contains(name) {
                errors.push(unknown(&format!("{list}.{name}"), "argument"));
            }
        }
        for name in action.arguments.iter().filter(|name| *name != "output") {
            if !page.args.contains_key(name) {
                errors.push(format!("page `{}` must set `{list}.{name}`", page.id));
            }
        }
        let schema = action.schema.clone().unwrap_or_default();
        for column in &page.columns {
            if let Some(field) = &column.field {
                let path = format!("{schema}.{field}");
                if contract.results.contains_key(&path) {
                    placed_results.push(path);
                } else {
                    errors.push(unknown(&format!("result.{path}"), "result field"));
                }
            }
        }
    }
    for status in libclankerd::MachineStatus::ALL.map(|status| status.to_string()) {
        if !overlay.status_words.state.contains_key(&status) {
            errors.push(format!(
                "machine status `{status}` has no word in `[status_words.state]`"
            ));
        }
    }
    for status in overlay.status_words.state.keys() {
        if !libclankerd::MachineStatus::ALL
            .iter()
            .any(|known| known.to_string() == *status)
        {
            errors.push(unknown(
                &format!("status_words.state.{status}"),
                "machine status",
            ));
        }
    }
    for rule in &overlay.diagnostics {
        if !argument(&rule.argument) {
            errors.push(unknown(&rule.argument, "argument"));
        }
        if ![
            ErrorKind::NotFound,
            ErrorKind::Conflict,
            ErrorKind::InvalidParameter,
            ErrorKind::Unavailable,
            ErrorKind::System,
        ]
        .iter()
        .any(|known| format!("{known:?}") == rule.kind)
        {
            errors.push(unknown(&rule.kind, "error kind"));
        }
    }
    for menu in &overlay.menus {
        for name in menu.items.iter().flat_map(|item| &item.actions) {
            if contract.actions.contains_key(name) {
                placed_actions.push(name);
            } else {
                errors.push(unknown(name, "action"));
            }
        }
    }
    for item in overlay.menus.iter().flat_map(|menu| &menu.items) {
        for status in item.selection.iter().flat_map(|s| &s.statuses) {
            if !libclankerd::MachineStatus::ALL
                .iter()
                .any(|known| known.to_string() == *status)
            {
                errors.push(unknown(
                    &format!("selection status {status}"),
                    "machine status",
                ));
            }
        }
    }
    for context in &overlay.context_menus {
        if context.menu.is_some() == !context.items.is_empty() {
            errors.push("a context menu needs exactly one of `menu` and `items`".to_owned());
        }
        if let Some(menu) = &context.menu
            && !overlay.menus.iter().any(|candidate| candidate.id == *menu)
        {
            errors.push(unknown(menu, "menu"));
        }
        for item in &context.items {
            if let ContextItem::Reference(path) = item
                && swift::referenced_item(overlay, path).is_none()
            {
                errors.push(unknown(path, "menu item"));
            }
        }
        for page in &context.pages {
            if !overlay.pages.iter().any(|candidate| candidate.id == *page) {
                errors.push(unknown(page, "page"));
            }
        }
    }
    for name in overlay.arguments.keys() {
        if !argument(name) {
            errors.push(unknown(name, "argument"));
        }
    }
    let excluded = |name: &str| {
        let parts: Vec<&str> = name.split('.').collect();
        overlay.exclusions.contains_key(name)
            || (1..parts.len()).any(|n| overlay.exclusions.contains_key(&parts[..n].join(".")))
            || parts
                .last()
                .is_some_and(|last| overlay.exclusions.contains_key(&format!("*.{last}")))
    };
    for (action, form) in &overlay.forms {
        let Some(known) = contract.actions.get(action) else {
            errors.push(unknown(action, "action"));
            continue;
        };
        for name in &form.fields {
            match overlay.arguments.get(name) {
                Some(placement)
                    if placement
                        .tab
                        .as_ref()
                        .is_some_and(|tab| form.tabs.contains(tab)) => {}
                Some(_) => errors.push(format!(
                    "form `{action}` field `{name}` needs a `tab` among {:?}",
                    form.tabs
                )),
                None => errors.push(unknown(name, "argument")),
            }
            if !name.starts_with(&format!("{action}.")) && !form.fixed.contains(name) {
                errors.push(format!("form `{action}` has the foreign field `{name}`"));
            }
        }
        for name in &form.fixed {
            if !form.fields.contains(name) {
                errors.push(format!(
                    "form `{action}` lists `{name}` as fixed, but not as a field"
                ));
            }
        }
        for argument in &known.arguments {
            let full = format!("{action}.{argument}");
            if !form.fields.contains(&full) && !excluded(&full) {
                errors.push(format!(
                    "form `{action}` neither has a field for `{full}` nor excludes it"
                ));
            }
        }
    }
    errors.extend(inspector::errors(contract, overlay));
    for name in overlay.exclusions.keys() {
        let known = if let Some(suffix) = name.strip_prefix("*.") {
            contract
                .actions
                .values()
                .any(|a| a.arguments.iter().any(|x| x == suffix))
        } else if name.starts_with("result.") {
            result(name)
        } else {
            match name.matches('.').count() {
                0 => contract.resources.contains(name),
                1 => contract.actions.contains_key(name),
                _ => argument(name),
            }
        };
        if !known {
            let kind = match name.matches('.').count() {
                _ if name.starts_with("result.") => "result field",
                0 => "resource",
                1 => "action",
                _ => "argument",
            };
            errors.push(unknown(name, kind));
        }
    }

    let unplaced = |name: &str| format!("`{name}` is neither placed nor excluded in the overlay");
    for resource in &contract.resources {
        if !excluded(resource) && !placed_resources.contains(&resource.as_str()) {
            errors.push(unplaced(resource));
        }
    }
    for (name, action) in &contract.actions {
        if !excluded(name) && !placed_actions.contains(&name.as_str()) {
            errors.push(unplaced(name));
        }
        for argument in &action.arguments {
            let full = format!("{name}.{argument}");
            if !excluded(&full) && !overlay.arguments.contains_key(&full) {
                errors.push(unplaced(&full));
            }
        }
    }
    for path in contract
        .results
        .iter()
        .filter(|(_, node)| node.kind != contract::Kind::Object)
        .map(|(path, _)| path)
    {
        let name = format!("result.{path}");
        let placed = placed_results.iter().any(|key| covers(key, path));
        if !placed && !excluded(&name) {
            errors.push(unplaced(&name));
        }
    }
    errors
}

pub(crate) fn unknown(name: &str, kind: &str) -> String {
    format!("overlay names `{name}`, but the contract has no such {kind}")
}
