// Covers loading and saving the Settings, broken files included.

use std::fs;
use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;
use std::time::Duration;

use tinypane_core::constants::data_folder::{BROKEN_FILE_SUFFIX, TEMPORARY_FILE_SUFFIX};
use tinypane_core::constants::settings::{
    DEFAULT_RECOVERY_REDRAW_MINUTES, MAX_LOGGED_SETTING_PROBLEMS, MAX_RECOVERY_REDRAW_MINUTES,
    MAX_SETTINGS_BYTES, RECOVERY_REDRAW_SETTING, SETTINGS_FILE_NAME,
};
use tinypane_core::engine::settings::{
    SettingProblem, SettingsError, calculate_recovery_interval, load_settings, parse_settings,
    save_settings,
};
use tinypane_core::platform::data_folder::DataFolder;
use tinypane_core::types::settings::Settings;

use crate::tools::log_capture::capture_logs;
use crate::tools::temp_data_folder::TempDataFolder;

fn count_level(lines: &[String], level: &str) -> usize {
    lines.iter().filter(|line| line.starts_with(level)).count()
}

/// Loads the settings from a folder holding `bytes` as `settings.json` and checks the whole
/// recovery: defaults, one warning, the bytes kept under another name, the original gone.
fn assert_unreadable_file_is_set_aside(bytes: &[u8]) {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    fs::write(temp.path().join(SETTINGS_FILE_NAME), bytes).unwrap();

    let (settings, lines) = capture_logs(|| load_settings(&data_folder));

    assert_eq!(settings, Settings::default());
    assert_eq!(count_level(&lines, "WARN"), 1, "{lines:?}");
    let broken_path = temp
        .path()
        .join(format!("{SETTINGS_FILE_NAME}{BROKEN_FILE_SUFFIX}"));
    assert_eq!(fs::read(broken_path).unwrap(), bytes);
    assert!(!temp.path().join(SETTINGS_FILE_NAME).exists());
}

#[test]
fn missing_file_gives_defaults_one_info_event_and_creates_no_file() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();

    let (settings, lines) = capture_logs(|| load_settings(&data_folder));

    assert_eq!(settings, Settings::default());
    assert_eq!(count_level(&lines, "INFO"), 1, "{lines:?}");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(!temp.path().join(SETTINGS_FILE_NAME).exists());
}

#[test]
fn broken_json_is_set_aside() {
    assert_unreadable_file_is_set_aside(b"{ \"unfinished\": ");
}

#[test]
fn json_array_is_set_aside() {
    assert_unreadable_file_is_set_aside(b"[1, 2, 3]");
}

#[test]
fn invalid_utf8_is_set_aside() {
    assert_unreadable_file_is_set_aside(&[b'{', 0x80, 0xFF, 0xC0, b'}']);
}

#[test]
fn empty_file_is_set_aside() {
    assert_unreadable_file_is_set_aside(b"");
}

#[test]
fn file_one_byte_over_the_limit_is_set_aside() {
    let mut bytes = vec![b' '; MAX_SETTINGS_BYTES + 1];
    bytes[0] = b'{';
    assert_unreadable_file_is_set_aside(&bytes);
}

#[test]
fn file_exactly_at_the_limit_is_read() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    let mut bytes = vec![b' '; MAX_SETTINGS_BYTES];
    bytes[0] = b'{';
    bytes[MAX_SETTINGS_BYTES - 1] = b'}';
    fs::write(temp.path().join(SETTINGS_FILE_NAME), bytes).unwrap();

    let (settings, lines) = capture_logs(|| load_settings(&data_folder));

    assert_eq!(settings, Settings::default());
    assert_eq!(count_level(&lines, "WARN"), 0, "{lines:?}");
    assert!(temp.path().join(SETTINGS_FILE_NAME).exists());
}

#[test]
fn an_earlier_broken_copy_is_replaced_by_the_newer_one() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    let broken_path = temp
        .path()
        .join(format!("{SETTINGS_FILE_NAME}{BROKEN_FILE_SUFFIX}"));
    fs::write(&broken_path, b"older").unwrap();
    fs::write(temp.path().join(SETTINGS_FILE_NAME), b"newer {").unwrap();

    let (settings, _) = capture_logs(|| load_settings(&data_folder));

    assert_eq!(settings, Settings::default());
    assert_eq!(fs::read(broken_path).unwrap(), b"newer {");
}

#[test]
fn settings_file_that_is_a_folder_gives_defaults_and_one_warning() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    fs::create_dir(temp.path().join(SETTINGS_FILE_NAME)).unwrap();

    let (settings, lines) = capture_logs(|| load_settings(&data_folder));

    assert_eq!(settings, Settings::default());
    assert_eq!(count_level(&lines, "WARN"), 1, "{lines:?}");
    assert!(temp.path().join(SETTINGS_FILE_NAME).is_dir());
}

#[test]
fn unknown_setting_gives_defaults_one_warning_with_its_name_and_keeps_the_file() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    let bytes = br#"{ "mysterySetting": 5 }"#;
    fs::write(temp.path().join(SETTINGS_FILE_NAME), bytes).unwrap();

    let (settings, lines) = capture_logs(|| load_settings(&data_folder));

    assert_eq!(settings, Settings::default());
    assert_eq!(count_level(&lines, "WARN"), 1, "{lines:?}");
    assert!(lines.iter().any(|line| line.contains("mysterySetting")));
    assert_eq!(
        fs::read(temp.path().join(SETTINGS_FILE_NAME)).unwrap(),
        bytes
    );
    assert!(
        !temp
            .path()
            .join(format!("{SETTINGS_FILE_NAME}{BROKEN_FILE_SUFFIX}"))
            .exists()
    );
}

#[test]
fn each_unknown_setting_gets_its_own_warning() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    fs::write(
        temp.path().join(SETTINGS_FILE_NAME),
        br#"{ "one": 1, "two": 2 }"#,
    )
    .unwrap();

    let (_, lines) = capture_logs(|| load_settings(&data_folder));

    assert_eq!(count_level(&lines, "WARN"), 2, "{lines:?}");
}

#[test]
fn unknown_setting_name_with_a_line_break_stays_on_one_log_line() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    fs::write(
        temp.path().join(SETTINGS_FILE_NAME),
        br#"{ "first\nWARN forged line": 1 }"#,
    )
    .unwrap();

    let (_, lines) = capture_logs(|| load_settings(&data_folder));

    assert_eq!(count_level(&lines, "WARN"), 1, "{lines:?}");
    assert!(lines.iter().all(|line| !line.contains('\n')));
}

#[test]
fn a_very_long_unknown_setting_name_is_logged_cut_to_a_short_length() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    let long_name = "k".repeat(60_000);
    fs::write(
        temp.path().join(SETTINGS_FILE_NAME),
        format!(r#"{{ "{long_name}": 1 }}"#),
    )
    .unwrap();

    let (_, lines) = capture_logs(|| load_settings(&data_folder));

    assert_eq!(count_level(&lines, "WARN"), 1, "{} lines", lines.len());
    let longest_run = lines[0].split(|c| c != 'k').map(str::len).max().unwrap();
    assert!(
        longest_run > 0 && longest_run <= 256,
        "{longest_run} characters of the name were logged"
    );
}

#[test]
fn empty_object_with_a_byte_order_mark_gives_no_warning() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    fs::write(temp.path().join(SETTINGS_FILE_NAME), "\u{feff}{}").unwrap();

    let (settings, lines) = capture_logs(|| load_settings(&data_folder));

    assert_eq!(settings, Settings::default());
    assert_eq!(count_level(&lines, "WARN"), 0, "{lines:?}");
    assert!(temp.path().join(SETTINGS_FILE_NAME).exists());
}

#[test]
fn saved_settings_load_back_the_same() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    let saved = Settings::default();

    save_settings(&data_folder, &saved).unwrap();
    let (loaded, lines) = capture_logs(|| load_settings(&data_folder));

    assert_eq!(loaded, saved);
    assert_eq!(count_level(&lines, "WARN"), 0, "{lines:?}");
}

#[test]
fn saving_leaves_the_file_whole_and_no_temporary_file() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();

    save_settings(&data_folder, &Settings::default()).unwrap();

    let text = fs::read_to_string(temp.path().join(SETTINGS_FILE_NAME)).unwrap();
    assert!(
        serde_json::from_str::<serde_json::Value>(&text)
            .unwrap()
            .is_object()
    );
    assert!(
        !temp
            .path()
            .join(format!("{SETTINGS_FILE_NAME}{TEMPORARY_FILE_SUFFIX}"))
            .exists()
    );
}

#[test]
fn saving_replaces_an_earlier_file() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    fs::write(temp.path().join(SETTINGS_FILE_NAME), "not json at all").unwrap();

    save_settings(&data_folder, &Settings::default()).unwrap();

    let (loaded, lines) = capture_logs(|| load_settings(&data_folder));
    assert_eq!(loaded, Settings::default());
    assert_eq!(count_level(&lines, "WARN"), 0, "{lines:?}");
}

#[test]
fn parse_of_an_empty_object_gives_defaults_and_no_problem() {
    let (settings, problems) = parse_settings("{}").unwrap();

    assert_eq!(settings, Settings::default());
    assert!(problems.is_empty());
}

#[test]
fn parse_drops_a_leading_byte_order_mark() {
    let (settings, problems) = parse_settings("\u{feff}{}").unwrap();

    assert_eq!(settings, Settings::default());
    assert!(problems.is_empty());
}

#[test]
fn parse_reports_an_unknown_setting_by_name_and_still_gives_defaults() {
    let (settings, problems) = parse_settings(r#"{ "mysterySetting": true }"#).unwrap();

    assert_eq!(settings, Settings::default());
    assert_eq!(problems.len(), 1);
    assert!(matches!(
        &problems[0],
        SettingProblem::Unknown { name } if name == "mysterySetting"
    ));
    assert!(problems[0].to_string().contains("mysterySetting"));
}

#[test]
fn parse_refuses_what_is_not_an_object() {
    for text in ["[1]", "5", "\"text\"", "null", "", "{ broken"] {
        assert!(
            matches!(parse_settings(text), Err(SettingsError::NotAnObject { .. })),
            "{text:?} was accepted"
        );
    }
}

/// FILE_SHARE_DELETE only: nobody else may read the file, but it could still be renamed, so
/// only a rule that keeps an unreadable file in place passes.
const SHARE_DELETE_ONLY: u32 = 4;

#[test]
fn valid_file_held_open_without_read_sharing_stays_in_place_and_loads_later() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    let settings_path = temp.path().join(SETTINGS_FILE_NAME);
    fs::write(&settings_path, b"{}").unwrap();
    let holder = OpenOptions::new()
        .read(true)
        .share_mode(SHARE_DELETE_ONLY)
        .open(&settings_path)
        .unwrap();

    let (held_settings, held_lines) = capture_logs(|| load_settings(&data_folder));

    assert_eq!(held_settings, Settings::default());
    assert_eq!(count_level(&held_lines, "WARN"), 1, "{held_lines:?}");
    assert!(settings_path.is_file());
    assert!(
        !temp
            .path()
            .join(format!("{SETTINGS_FILE_NAME}{BROKEN_FILE_SUFFIX}"))
            .exists()
    );
    drop(holder);
    let (later_settings, later_lines) = capture_logs(|| load_settings(&data_folder));
    assert_eq!(later_settings, Settings::default());
    assert_eq!(count_level(&later_lines, "WARN"), 0, "{later_lines:?}");
    assert_eq!(fs::read(&settings_path).unwrap(), b"{}");
}

fn load_with_unknown_settings(count: usize) -> Vec<String> {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    let members: Vec<String> = (0..count)
        .map(|number| format!("\"s{number}\": 1"))
        .collect();
    fs::write(
        temp.path().join(SETTINGS_FILE_NAME),
        format!("{{{}}}", members.join(",")),
    )
    .unwrap();
    capture_logs(|| load_settings(&data_folder)).1
}

#[test]
fn refused_settings_up_to_the_cap_get_one_warning_each() {
    let lines = load_with_unknown_settings(MAX_LOGGED_SETTING_PROBLEMS);

    assert_eq!(
        count_level(&lines, "WARN"),
        MAX_LOGGED_SETTING_PROBLEMS,
        "{lines:?}"
    );
}

#[test]
fn refused_settings_over_the_cap_get_one_more_warning_with_the_count_of_the_rest() {
    let lines = load_with_unknown_settings(MAX_LOGGED_SETTING_PROBLEMS + 1);

    assert_eq!(
        count_level(&lines, "WARN"),
        MAX_LOGGED_SETTING_PROBLEMS + 1,
        "{lines:?}"
    );
    assert!(lines.last().unwrap().contains("count=1"), "{lines:?}");
}

#[test]
fn file_of_short_unknown_keys_at_the_size_limit_logs_the_cap_plus_one_warning() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    let mut text = String::from("{");
    let mut number = 0;
    while text.len() + 40 < MAX_SETTINGS_BYTES {
        text.push_str(&format!("\"k{number}\":1,"));
        number += 1;
    }
    text.push_str("\"last\":1}");
    assert!(text.len() <= MAX_SETTINGS_BYTES && number > 1_000);
    fs::write(temp.path().join(SETTINGS_FILE_NAME), text).unwrap();

    let (_, lines) = capture_logs(|| load_settings(&data_folder));

    assert_eq!(
        count_level(&lines, "WARN"),
        MAX_LOGGED_SETTING_PROBLEMS + 1,
        "a flood of refused settings must not flood the log"
    );
}

// ---------------------------------------------------------------------------------------------
// The Recovery redraw interval

/// A settings file with the one setting set to `value_json`, which is JSON text.
fn build_settings_text(value_json: &str) -> String {
    format!("{{ \"{RECOVERY_REDRAW_SETTING}\": {value_json} }}")
}

/// Loads a folder holding `text` as `settings.json`; returns what was loaded, what was logged,
/// and whether the file is still exactly `text` with no set-aside copy next to it.
fn load_text(text: &str) -> (Settings, Vec<String>, bool) {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    fs::write(temp.path().join(SETTINGS_FILE_NAME), text).unwrap();

    let (settings, lines) = capture_logs(|| load_settings(&data_folder));

    let is_file_untouched = fs::read(temp.path().join(SETTINGS_FILE_NAME)).unwrap()
        == text.as_bytes()
        && !temp
            .path()
            .join(format!("{SETTINGS_FILE_NAME}{BROKEN_FILE_SUFFIX}"))
            .exists();
    (settings, lines, is_file_untouched)
}

#[test]
fn the_setting_is_named_recovery_redraw_minutes_and_its_limits_are_0_to_1440_with_60_as_default() {
    assert_eq!(RECOVERY_REDRAW_SETTING, "recoveryRedrawMinutes");
    assert_eq!(DEFAULT_RECOVERY_REDRAW_MINUTES, 60);
    assert_eq!(MAX_RECOVERY_REDRAW_MINUTES, 1_440);
}

#[test]
fn a_missing_setting_gives_sixty_minutes() {
    let (settings, problems) = parse_settings("{}").unwrap();

    assert_eq!(settings.recovery_redraw_minutes, 60);
    assert_eq!(Settings::default().recovery_redraw_minutes, 60);
    assert!(problems.is_empty());
}

#[test]
fn a_value_from_one_to_the_maximum_is_used_and_no_problem_is_reported() {
    for minutes in [1, 90, MAX_RECOVERY_REDRAW_MINUTES] {
        let (settings, problems) =
            parse_settings(&build_settings_text(&minutes.to_string())).unwrap();

        assert_eq!(settings.recovery_redraw_minutes, minutes);
        assert!(problems.is_empty(), "{minutes}: {problems:?}");
    }
}

#[test]
fn the_name_in_the_file_is_the_literal_recovery_redraw_minutes() {
    let (settings, problems) = parse_settings(r#"{ "recoveryRedrawMinutes": 90 }"#).unwrap();

    assert_eq!(settings.recovery_redraw_minutes, 90);
    assert!(problems.is_empty(), "{problems:?}");
}

#[test]
fn zero_is_valid_and_turns_the_redraw_off() {
    let (settings, problems) = parse_settings(&build_settings_text("0")).unwrap();

    assert_eq!(settings.recovery_redraw_minutes, 0);
    assert!(problems.is_empty());
    assert_eq!(calculate_recovery_interval(&settings), None);
}

#[test]
fn the_interval_is_the_minutes_as_a_duration() {
    let minutes_and_intervals = [
        (60, Duration::from_secs(60 * 60)),
        (1, Duration::from_secs(60)),
        (
            MAX_RECOVERY_REDRAW_MINUTES,
            Duration::from_secs(24 * 60 * 60),
        ),
    ];
    for (minutes, interval) in minutes_and_intervals {
        let settings = Settings {
            recovery_redraw_minutes: minutes,
        };

        assert_eq!(
            calculate_recovery_interval(&settings),
            Some(interval),
            "{minutes}"
        );
    }
    assert_eq!(
        calculate_recovery_interval(&Settings::default()),
        Some(Duration::from_secs(60 * 60))
    );
}

#[test]
fn a_value_that_is_not_a_whole_number_from_0_to_1440_gives_the_default_and_one_problem() {
    for value_json in [
        "-1", "60.5", "60.0", "\"60\"", "null", "1441", "true", "[60]", "1e2",
    ] {
        let (settings, problems) = parse_settings(&build_settings_text(value_json)).unwrap();

        assert_eq!(settings.recovery_redraw_minutes, 60, "{value_json}");
        assert_eq!(
            problems,
            [SettingProblem::InvalidNumber {
                name: RECOVERY_REDRAW_SETTING,
                max: MAX_RECOVERY_REDRAW_MINUTES,
                default: DEFAULT_RECOVERY_REDRAW_MINUTES,
            }],
            "{value_json}"
        );
    }
}

#[test]
fn the_problem_names_the_setting_the_allowed_numbers_and_the_default() {
    let (_, problems) = parse_settings(&build_settings_text("1441")).unwrap();

    let text = problems[0].to_string();

    assert!(text.contains(RECOVERY_REDRAW_SETTING), "{text}");
    assert!(text.contains("a whole number from 0 to 1440"), "{text}");
    assert!(text.contains("60"), "{text}");
}

#[test]
fn the_problem_never_shows_the_value_it_refused() {
    let (_, problems) = parse_settings(&build_settings_text("\"secret-text-42\"")).unwrap();

    assert!(
        !problems[0].to_string().contains("secret-text-42"),
        "{problems:?}"
    );
}

#[test]
fn an_invalid_value_gives_the_default_one_warning_with_the_name_and_leaves_the_file_as_it_was() {
    for value_json in ["-1", "60.5", "60.0", "\"60\"", "null", "1441"] {
        let text = build_settings_text(value_json);

        let (settings, lines, is_file_untouched) = load_text(&text);

        assert_eq!(settings, Settings::default(), "{value_json}");
        assert_eq!(count_level(&lines, "WARN"), 1, "{value_json}: {lines:?}");
        assert!(
            lines
                .iter()
                .any(|line| line.contains(RECOVERY_REDRAW_SETTING)),
            "{value_json}: {lines:?}"
        );
        assert!(is_file_untouched, "{value_json}");
    }
}

#[test]
fn an_unknown_setting_beside_an_invalid_one_gets_its_own_problem() {
    let text = format!("{{ \"{RECOVERY_REDRAW_SETTING}\": -1, \"mysterySetting\": 1 }}");

    let (settings, lines, is_file_untouched) = load_text(&text);

    assert_eq!(settings, Settings::default());
    assert_eq!(count_level(&lines, "WARN"), 2, "{lines:?}");
    assert!(lines.iter().any(|line| line.contains("mysterySetting")));
    assert!(
        lines
            .iter()
            .any(|line| line.contains(RECOVERY_REDRAW_SETTING))
    );
    assert!(is_file_untouched);
}

#[test]
fn a_valid_value_beside_an_unknown_setting_is_kept() {
    let text = format!("{{ \"{RECOVERY_REDRAW_SETTING}\": 90, \"mysterySetting\": 1 }}");

    let (settings, lines, is_file_untouched) = load_text(&text);

    assert_eq!(settings.recovery_redraw_minutes, 90);
    assert_eq!(count_level(&lines, "WARN"), 1, "{lines:?}");
    assert!(is_file_untouched);
}

#[test]
fn a_valid_file_with_the_setting_is_loaded_without_a_warning() {
    let (settings, lines, is_file_untouched) = load_text(&build_settings_text("0"));

    assert_eq!(settings.recovery_redraw_minutes, 0);
    assert_eq!(count_level(&lines, "WARN"), 0, "{lines:?}");
    assert!(is_file_untouched);
}

#[test]
fn saving_writes_exactly_one_name_which_is_recovery_redraw_minutes_and_loading_gives_the_same() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    let saved = Settings {
        recovery_redraw_minutes: 90,
    };
    assert_ne!(saved, Settings::default());

    save_settings(&data_folder, &saved).unwrap();

    let text = fs::read_to_string(temp.path().join(SETTINGS_FILE_NAME)).unwrap();
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    let names: Vec<&String> = value.as_object().unwrap().keys().collect();
    assert_eq!(names, [RECOVERY_REDRAW_SETTING]);
    assert_eq!(RECOVERY_REDRAW_SETTING, "recoveryRedrawMinutes");
    assert_eq!(value[RECOVERY_REDRAW_SETTING], 90);
    let (loaded, lines) = capture_logs(|| load_settings(&data_folder));
    assert_eq!(loaded, saved);
    assert_eq!(count_level(&lines, "WARN"), 0, "{lines:?}");
}
