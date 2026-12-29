use super::common;

use clankerd_proto::{guest, rootdisk, tunnel, varlink};
use serde_json::json;

#[test]
fn guest_replies_distinguish_varlink_errors_from_service_rejections() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = common::Guestd::spawn_lenient(dir.path());

    for (method, parameters, error) in [
        (
            "io.clankerd.Guest.Unknown",
            json!({}),
            varlink::ERROR_METHOD_NOT_FOUND,
        ),
        (
            guest::METHOD_EXEC_CREATE,
            json!({}),
            varlink::ERROR_INVALID_PARAMETER,
        ),
        (
            rootdisk::METHOD_FORMAT_EXT4,
            json!({}),
            varlink::ERROR_INVALID_PARAMETER,
        ),
        (
            tunnel::METHOD_UNLISTEN,
            json!({"id": "abc"}),
            varlink::ERROR_INVALID_PARAMETER,
        ),
        (
            tunnel::METHOD_UNLISTEN,
            json!({"id": 42}),
            tunnel::ERROR_NO_SUCH_LISTENER,
        ),
        (
            rootdisk::METHOD_FINISH_POPULATION,
            json!({}),
            guest::ERROR_INVALID_PARAMETER,
        ),
    ] {
        let reply = daemon.call(method, &parameters);
        assert_eq!(reply.error.as_deref(), Some(error), "{method}");
    }
}
