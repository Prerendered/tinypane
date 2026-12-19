// Covers the refusal of administrator rights.

use tinypane_core::engine::core_start::CoreError;
use tinypane_core::engine::subcommand::run_subcommand;
use tinypane_core::types::start_options::{StartOptions, Subcommand};

use crate::tools::fake_platform::{build_fake_platform, build_fake_platform_with_failing_rights};
use crate::tools::temp_data_folder::TempDataFolder;

fn build_options(temp: &TempDataFolder) -> StartOptions {
    StartOptions {
        subcommand: Subcommand::RunCore,
        data_folder_path: Some(temp.path().join("data")),
    }
}

#[test]
fn admin_token_is_refused_and_no_data_folder_is_created() {
    let temp = TempDataFolder::create();
    let options = build_options(&temp);

    let result = run_subcommand(&options, &build_fake_platform(true));

    assert!(matches!(result, Err(CoreError::RunsAsAdmin)));
    assert!(!temp.path().join("data").exists());
}

#[test]
fn failing_rights_check_is_refused_and_no_data_folder_is_created() {
    let temp = TempDataFolder::create();
    let options = build_options(&temp);

    let result = run_subcommand(&options, &build_fake_platform_with_failing_rights());

    assert!(matches!(result, Err(CoreError::RightsUnknown { .. })));
    assert!(!temp.path().join("data").exists());
}

#[test]
fn admin_token_is_refused_before_the_default_data_folder_is_looked_up() {
    let options = StartOptions {
        subcommand: Subcommand::RunCore,
        data_folder_path: None,
    };

    // The fake locator fails the test when asked, so reaching it would fail this one.
    let result = run_subcommand(&options, &build_fake_platform(true));

    assert!(matches!(result, Err(CoreError::RunsAsAdmin)));
}
