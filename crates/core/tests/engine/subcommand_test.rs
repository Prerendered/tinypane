// Covers the refusal of administrator rights.

use tinypane_core::engine::core_start::{CoreError, format_exit_reason};
use tinypane_core::engine::subcommand::run_subcommand;
use tinypane_core::types::start_options::{StartOptions, Subcommand};

use crate::tools::fake_platform::{build_fake_platform, build_fake_platform_with_failing_rights};
use crate::tools::temp_data_folder::TempDataFolder;

fn build_options(temp: &TempDataFolder) -> StartOptions {
    StartOptions {
        subcommand: Subcommand::RunCore,
        data_folder_path: Some(temp.path().join("data")),
        is_screen_simulated: true,
        simulated_screen_actions: Vec::new(),
        ignored_screen_value: None,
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
        is_screen_simulated: true,
        simulated_screen_actions: Vec::new(),
        ignored_screen_value: None,
    };

    // The fake locator fails the test when asked, so reaching it would fail this one.
    let result = run_subcommand(&options, &build_fake_platform(true));

    assert!(matches!(result, Err(CoreError::RunsAsAdmin)));
}

// Every test below uses the Simulated screen, so no start of the Bring-up test can reach a port.
fn build_bring_up_options() -> StartOptions {
    StartOptions {
        subcommand: Subcommand::BringUpTest,
        data_folder_path: None,
        is_screen_simulated: true,
        simulated_screen_actions: Vec::new(),
        ignored_screen_value: None,
    }
}

#[test]
fn bring_up_test_with_an_admin_token_is_refused() {
    let result = run_subcommand(&build_bring_up_options(), &build_fake_platform(true));

    assert!(matches!(result, Err(CoreError::RunsAsAdmin)));
}

#[test]
fn bring_up_test_with_a_failing_rights_check_is_refused() {
    let result = run_subcommand(
        &build_bring_up_options(),
        &build_fake_platform_with_failing_rights(),
    );

    assert!(matches!(result, Err(CoreError::RightsUnknown { .. })));
}

#[test]
fn the_refusal_of_an_admin_token_reads_the_same_for_the_bring_up_test() {
    let error = run_subcommand(&build_bring_up_options(), &build_fake_platform(true)).unwrap_err();

    let reason = format_exit_reason(&error);
    assert!(!reason.contains('\n') && !reason.contains('\r'), "{reason}");
}
