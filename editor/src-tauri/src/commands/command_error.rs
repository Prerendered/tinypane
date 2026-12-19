// The one error shape that crosses from the editor's Rust side to its web side.

use serde::Serialize;

/// Serialised as `{ "code": "<kebab-case variant>", "message": "<detail>" }`.
///
/// The web side branches on `code`, so renaming a variant is a breaking change for it.
#[derive(Debug, thiserror::Error, Serialize)]
#[serde(tag = "code", content = "message", rename_all = "kebab-case")]
pub enum CommandError {
    #[error("the core is not reachable: {0}")]
    CoreUnreachable(String),
}
