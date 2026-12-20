// Replays a second start of the Core with the same Data folder.

use tinypane_core::engine::core_start::{CoreError, format_exit_reason};
use tinypane_core::engine::subcommand::run_subcommand;
use tinypane_core::types::settings::Settings;
use tinypane_core::types::start_options::{StartOptions, Subcommand};

use crate::tools::core_harness::CoreHarness;
use crate::tools::fake_platform::build_fake_platform;
use crate::tools::temp_data_folder::TempDataFolder;

fn build_options(path: std::path::PathBuf) -> StartOptions {
    StartOptions {
        subcommand: Subcommand::RunCore,
        data_folder_path: Some(path),
        is_screen_simulated: true,
        simulated_screen_actions: Vec::new(),
        ignored_screen_value: None,
    }
}

fn build_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn second_start_with_the_same_folder_is_refused_in_one_line_and_the_first_keeps_running() {
    let temp = TempDataFolder::create();
    let options = build_options(temp.path().join("data"));
    let first = CoreHarness::start(&options).unwrap();

    let second = run_subcommand(&options, &build_fake_platform(false));

    let Err(error) = second else {
        panic!("a second Core ran with the same Data folder");
    };
    assert!(matches!(error, CoreError::AlreadyRunning { .. }));
    let reason = format_exit_reason(&error);
    assert!(
        !reason.contains('\n') && !reason.contains('\r'),
        "{reason:?}"
    );
    assert!(reason.contains("already running"), "{reason:?}");
    assert!(
        reason.contains(&temp.path().join("data").display().to_string()),
        "{reason:?}"
    );
    let settings = build_runtime().block_on(first.engine().get_settings());
    assert_eq!(settings, Ok(Settings::default()));
}

#[test]
fn start_works_again_after_the_first_core_shut_down() {
    let temp = TempDataFolder::create();
    let options = build_options(temp.path().join("data"));
    CoreHarness::start(&options).unwrap().shut_down().unwrap();

    let second = CoreHarness::start(&options).unwrap();

    let settings = build_runtime().block_on(second.engine().get_settings());
    assert_eq!(settings, Ok(Settings::default()));
}

#[test]
fn start_works_again_after_the_first_harness_was_dropped() {
    let temp = TempDataFolder::create();
    let options = build_options(temp.path().join("data"));
    drop(CoreHarness::start(&options).unwrap());

    let second = CoreHarness::start(&options);

    assert!(second.is_ok());
}

#[test]
fn two_different_folders_run_side_by_side() {
    let temp = TempDataFolder::create();
    let first = CoreHarness::start(&build_options(temp.path().join("one"))).unwrap();
    let second = CoreHarness::start(&build_options(temp.path().join("two"))).unwrap();
    let runtime = build_runtime();

    let first_answer = runtime.block_on(first.engine().get_settings());
    let second_answer = runtime.block_on(second.engine().get_settings());

    assert_eq!(first_answer, Ok(Settings::default()));
    assert_eq!(second_answer, Ok(Settings::default()));
}

#[test]
fn a_refused_second_start_leaves_the_first_ones_folder_usable() {
    let temp = TempDataFolder::create();
    let options = build_options(temp.path().join("data"));
    let first = CoreHarness::start(&options).unwrap();
    let _ = run_subcommand(&options, &build_fake_platform(false));

    first.shut_down().unwrap();

    assert!(CoreHarness::start(&options).is_ok());
}
