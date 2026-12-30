use crate::generate;

const OVERLAY: &str = include_str!("../../../swift/RogerRoger/overlay.toml");

fn generate_with(overlay: &str) -> Result<(), String> {
    generate(&clankerd_commands::describe_contract(), overlay).map(drop)
}

#[test]
fn an_overlay_name_the_contract_lacks_fails_naming_it() {
    let overlay = format!(
        "{OVERLAY}\n[arguments.\"machine.create.colour\"]\ncomponent = \"text\"\nlabel = \"Colour\"\n"
    );
    let error = generate_with(&overlay).unwrap_err();
    assert!(error.contains("machine.create.colour"), "{error}");
    assert!(
        error.contains("the contract has no such argument"),
        "{error}"
    );
}

#[test]
fn a_contract_item_missing_from_the_overlay_fails_naming_it() {
    let overlay: String = OVERLAY
        .lines()
        .filter(|line| !line.starts_with("\"machine.create.memory\""))
        .map(|line| format!("{line}\n"))
        .collect();
    let error = generate_with(&overlay).unwrap_err();
    assert!(error.contains("machine.create.memory"), "{error}");
    assert!(error.contains("neither placed nor excluded"), "{error}");
}

#[test]
fn a_status_word_without_a_contract_status_fails_naming_it() {
    let overlay = OVERLAY.replace("dead = \"Dead\"", "zombie = \"Zombie\"");
    let error = generate_with(&overlay).unwrap_err();
    assert!(error.contains("status_words.state.zombie"), "{error}");
    assert!(
        error.contains("machine status `dead` has no word"),
        "{error}"
    );
}

#[test]
fn a_column_source_that_does_not_fit_its_page_fails_naming_the_column() {
    let overlay = OVERLAY.replace(
        "{ id = \"name\", label = \"Name\", field = \"name\" }",
        "{ id = \"name\", label = \"Name\", argument = \"machine.create.name\" }",
    );
    let error = generate_with(&overlay).unwrap_err();
    assert!(error.contains("column `machines.name`"), "{error}");
}

#[test]
fn a_selection_status_the_contract_lacks_fails_naming_it() {
    let overlay = OVERLAY.replace("statuses = [\"created\", ", "statuses = [\"paused\", ");
    let error = generate_with(&overlay).unwrap_err();
    assert!(error.contains("selection status paused"), "{error}");
}

#[test]
fn a_list_page_without_a_key_fails_naming_the_page() {
    let overlay = OVERLAY.replacen("key = \"id\"\n", "", 1);
    let error = generate_with(&overlay).unwrap_err();
    assert!(
        error.contains("page `images` needs a `key` field"),
        "{error}"
    );
}

fn generated(overlay: &str, file: &str) -> String {
    generate(&clankerd_commands::describe_contract(), overlay)
        .unwrap()
        .into_iter()
        .find(|(name, _)| name == file)
        .unwrap()
        .1
}

#[test]
fn the_new_machine_form_places_each_field_on_its_tab_in_overlay_order() {
    let forms = generated(OVERLAY, "Forms.swift");
    assert!(
        forms.contains("tabs: [\"General\", \"Storage\", \"Network\", \"Advanced\"]"),
        "{forms}"
    );
    assert!(
        forms.contains(
            "FormField(argument: Arguments.machineCreateMemory, component: .byteSize, tab: \"General\")"
        ),
        "{forms}"
    );
    let name = forms.find("machineCreateName").unwrap();
    let image = forms.find("machineCreateImage").unwrap();
    assert!(name < image, "{forms}");
}

#[test]
fn a_form_missing_a_contract_argument_fails_naming_it() {
    let overlay = OVERLAY.replace("    \"machine.create.tty\",\n", "");
    let error = generate_with(&overlay).unwrap_err();
    assert!(error.contains("machine.create.tty"), "{error}");
    assert!(error.contains("form `machine.create`"), "{error}");
}

#[test]
fn a_form_field_on_a_tab_the_form_lacks_fails_naming_it() {
    let overlay = OVERLAY.replace(
        "\"machine.create.tty\" = { component = \"toggle\", tab = \"Advanced\"",
        "\"machine.create.tty\" = { component = \"toggle\", tab = \"Terminal\"",
    );
    let error = generate_with(&overlay).unwrap_err();
    assert!(
        error.contains("field `machine.create.tty` needs a `tab`"),
        "{error}"
    );
}
