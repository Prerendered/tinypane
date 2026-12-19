// The user's choices for the Core itself.

use serde::Serialize;

/// What the user chose in `settings.json`. Every field has a default, so a missing file is a
/// valid one.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {}
