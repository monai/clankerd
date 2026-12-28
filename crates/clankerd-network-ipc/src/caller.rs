//! Who may call the network helper: the pure accept/reject decision.
//!
//! The macOS boundary extracts a peer's Team ID and signing identifier
//! from its code signature (see `xpc.c`) and calls [`peer_accepted`]
//! with the helper's own Team ID and this channel's identifier rule.
//! The decision itself knows no XPC, signing or channel state, so the
//! Team ID path is testable on Linux.

use crate::channel::signing_identifier;
use crate::channel::{CLI_PROGRAM, MCP_PROGRAM, ROGER_ROGER_BUNDLE_ID};

/// The channel's exact signing-identifier list for helper callers:
/// the channel prefix plus the published `vmctl`, `clankerd-mcp` and
/// `clankerd-vmspawn` names (e.g. `io.clankerd.dev.vmctl-dev`), plus
/// the channel's Roger Roger bundle ID, which calls the library
/// in-process. Exactly four: Publish signs only the published names,
/// so no base-form aliases exist. Membership is exact; a prefix match
/// is not enough.
pub fn allowed_identifiers() -> Vec<String> {
    vec![
        signing_identifier(CLI_PROGRAM),
        signing_identifier(MCP_PROGRAM),
        signing_identifier("clankerd-vmspawn"),
        ROGER_ROGER_BUNDLE_ID.to_owned(),
    ]
}

/// Accept a peer iff its signing identifier is in `allowed_identifiers`
/// and, when the helper itself has a Team ID, the peer's Team ID equals
/// it. An ad hoc helper (no Team ID) checks the identifier only.
pub fn peer_accepted(
    helper_team_id: Option<&str>,
    allowed_identifiers: &[&str],
    peer_team_id: Option<&str>,
    peer_identifier: &str,
) -> bool {
    if !allowed_identifiers.contains(&peer_identifier) {
        return false;
    }
    match helper_team_id {
        Some(helper_team_id) => peer_team_id == Some(helper_team_id),
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STABLE: &[&str] = &[
        "io.clankerd.vmctl",
        "io.clankerd.clankerd-mcp",
        "io.clankerd.clankerd-vmspawn",
        "io.clankerd.rogerroger",
    ];
    const DEV: &[&str] = &[
        "io.clankerd.dev.vmctl-dev",
        "io.clankerd.dev.clankerd-mcp-dev",
        "io.clankerd.dev.clankerd-vmspawn",
        "io.clankerd.rogerroger.dev",
    ];

    #[test]
    fn same_team_and_good_identifier_accepts() {
        assert!(peer_accepted(
            Some("TEAM123"),
            STABLE,
            Some("TEAM123"),
            "io.clankerd.vmctl"
        ));
    }

    #[test]
    fn other_team_rejects() {
        assert!(!peer_accepted(
            Some("TEAM123"),
            STABLE,
            Some("OTHER"),
            "io.clankerd.vmctl"
        ));
    }

    #[test]
    fn missing_peer_team_when_helper_has_one_rejects() {
        assert!(!peer_accepted(
            Some("TEAM123"),
            STABLE,
            None,
            "io.clankerd.vmctl"
        ));
    }

    #[test]
    fn ad_hoc_helper_with_good_identifier_accepts() {
        assert!(peer_accepted(None, STABLE, None, "io.clankerd.vmctl"));
        // A peer Team ID does not matter when the helper has none.
        assert!(peer_accepted(
            None,
            STABLE,
            Some("TEAM123"),
            "io.clankerd.clankerd-mcp"
        ));
    }

    #[test]
    fn ad_hoc_helper_with_bad_identifier_rejects() {
        assert!(!peer_accepted(None, STABLE, None, "com.example.evil"));
        assert!(!peer_accepted(None, STABLE, None, "io.clankerd.vmctl-dev"));
    }

    #[test]
    fn stable_helper_with_dev_identifier_rejects() {
        assert!(!peer_accepted(
            Some("TEAM123"),
            STABLE,
            Some("TEAM123"),
            "io.clankerd.dev.vmctl"
        ));
    }

    #[test]
    fn dev_helper_accepts_its_roger_roger_but_not_stables() {
        assert!(peer_accepted(
            Some("TEAM123"),
            DEV,
            Some("TEAM123"),
            "io.clankerd.rogerroger.dev"
        ));
        assert!(!peer_accepted(
            Some("TEAM123"),
            DEV,
            Some("TEAM123"),
            "io.clankerd.rogerroger"
        ));
    }

    #[test]
    fn channel_allowed_identifiers_are_exactly_the_published_four() {
        let expected: Vec<String> = match crate::channel::CHANNEL {
            "stable" => STABLE.iter().map(|id| id.to_string()).collect(),
            "dev" => DEV.iter().map(|id| id.to_string()).collect(),
            other => panic!("unexpected channel {other}"),
        };
        assert_eq!(allowed_identifiers(), expected);
    }
}
