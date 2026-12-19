// Finds the component host executable Cargo built beside the core's own.

use std::env;
use std::path::{Path, PathBuf};

const COMPONENT_HOST_BINARY_NAME: &str = "tinypane-component-host";

/// Path of the component host executable for the profile under test.
///
/// Cargo only tells a crate where its own binaries are, so this takes the core's and
/// looks beside it — the same place the core looks at run time. A `cargo test` run from
/// the repo root builds every binary before any test starts.
pub fn get_component_host_path() -> PathBuf {
    let core_binary = Path::new(env!("CARGO_BIN_EXE_tinypane-core"));
    let binary_folder = core_binary.parent().unwrap();
    binary_folder.join(format!(
        "{COMPONENT_HOST_BINARY_NAME}{}",
        env::consts::EXE_SUFFIX
    ))
}
