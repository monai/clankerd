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
