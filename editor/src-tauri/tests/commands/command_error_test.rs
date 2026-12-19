// Guards the error shape the web side parses; a silent change here turns every error into "unknown".

use serde_json::json;
use tinypane_editor_lib::commands::command_error::CommandError;

#[test]
fn command_error_serialises_as_code_and_message() {
    let error = CommandError::CoreUnreachable("connection refused".to_owned());

    let json = serde_json::to_value(error).unwrap();

    assert_eq!(
        json,
        json!({ "code": "core-unreachable", "message": "connection refused" })
    );
}
