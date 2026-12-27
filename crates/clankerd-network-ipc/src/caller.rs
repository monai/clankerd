//! Who may call the network helper: the pure accept/reject decision.
//!
//! The macOS boundary extracts a peer's Team ID and signing identifier
//! from its code signature (see `xpc.c`) and calls [`peer_accepted`]
//! with the helper's own Team ID and this channel's identifier rule.
//! The decision itself knows no XPC, signing or channel state, so the
//! Team ID path is testable on Linux.

use crate::channel::signing_identifier;
use crate::channel::{CLI_PROGRAM, MCP_PROGRAM, ROGER_ROGER_BUNDLE_ID, SIGNING_PREFIX};

/// The channel's exact signing-identifier list for helper callers:
/// the channel prefix plus `vmctl`, `clankerd-mcp` and
/// `clankerd-vmspawn` (as published, e.g. `io.clankerd.dev.vmctl-dev`,
/// and in the base form the ticket names, e.g. `io.clankerd.dev.vmctl`),
/// plus the channel's Roger Roger bundle ID, which calls the library
/// in-process. Membership is exact; a prefix match is not enough.
pub fn allowed_identifiers() -> Vec<String> {
    let mut identifiers = vec![
        signing_identifier(CLI_PROGRAM),
        signing_identifier(MCP_PROGRAM),
        signing_identifier("clankerd-vmspawn"),
        format!("{SIGNING_PREFIX}vmctl"),
        format!("{SIGNING_PREFIX}clankerd-mcp"),
        format!("{SIGNING_PREFIX}clankerd-vmspawn"),
        ROGER_ROGER_BUNDLE_ID.to_owned(),
    ];
    identifiers.sort();
    identifiers.dedup();
    identifiers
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
    use crate::channel::{CLI_PROGRAM, MCP_PROGRAM, ROGER_ROGER_BUNDLE_ID, SIGNING_PREFIX};

    const STABLE: &[&str] = &[
        "io.clankerd.vmctl",
        "io.clankerd.clankerd-mcp",
        "io.clankerd.clankerd-vmspawn",
        "io.clankerd.rogerroger",
    ];
    const DEV: &[&str] = &[
        "io.clankerd.dev.vmctl",
        "io.clankerd.dev.clankerd-mcp",
        "io.clankerd.dev.clankerd-vmspawn",
        "io.clankerd.dev.vmctl-dev",
        "io.clankerd.dev.clankerd-mcp-dev",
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
    fn channel_allowed_identifiers_cover_published_and_base_forms() {
        let allowed = allowed_identifiers();
        for expected in [
            signing_identifier(CLI_PROGRAM),
            signing_identifier(MCP_PROGRAM),
            signing_identifier("clankerd-vmspawn"),
            format!("{SIGNING_PREFIX}vmctl"),
            format!("{SIGNING_PREFIX}clankerd-mcp"),
            format!("{SIGNING_PREFIX}clankerd-vmspawn"),
            ROGER_ROGER_BUNDLE_ID.to_owned(),
        ] {
            assert!(
                allowed.contains(&expected),
                "missing {expected} in {allowed:?}"
            );
        }
        let mut sorted = allowed.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(allowed, sorted, "allowed identifiers are sorted and unique");
        if crate::channel::CHANNEL == "stable" {
            assert!(!allowed.iter().any(|id| id.starts_with("io.clankerd.dev.")));
        } else {
            assert!(!allowed.iter().any(|id| *id == "io.clankerd.vmctl"));
            assert!(!allowed.iter().any(|id| *id == "io.clankerd.rogerroger"));
        }
    }
}
