use clankerd_commands::helper::parse_helper_version;

#[test]
fn parse_helper_version_reads_the_version_token() {
    assert_eq!(
        parse_helper_version("clankerd-network 0.1.0 (dev)\n"),
        Some("0.1.0".to_owned())
    );
    assert_eq!(parse_helper_version(""), None);
    assert_eq!(parse_helper_version("clankerd-network\n"), None);
}
