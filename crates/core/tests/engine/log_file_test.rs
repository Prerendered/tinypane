// Covers the log file's size limit and its recovery from errors.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use tinypane_core::constants::log::{LOG_FILE_PATH, MAX_LOG_FILE_BYTES, ROTATED_LOG_SUFFIX};
use tinypane_core::engine::log_file::LogFile;

use crate::tools::temp_data_folder::TempDataFolder;

const LINE_BYTES: usize = 100;

fn get_log_path(temp: &TempDataFolder) -> PathBuf {
    temp.path().join(LOG_FILE_PATH)
}

fn get_rotated_path(log_path: &Path) -> PathBuf {
    let mut name = log_path.as_os_str().to_owned();
    name.push(ROTATED_LOG_SUFFIX);
    PathBuf::from(name)
}

/// A numbered line of exactly `LINE_BYTES` bytes, line break included.
fn build_numbered_line(number: usize) -> String {
    let start = format!("line {number:08} ");
    let padding = "-".repeat(LINE_BYTES - start.len() - 1);
    format!("{start}{padding}\n")
}

fn write_line(log_file: &mut LogFile, line: &str) {
    let written = log_file.write(line.as_bytes()).unwrap();
    assert_eq!(written, line.len(), "a line must be taken whole");
}

fn read_lines(path: &Path) -> Vec<String> {
    let text = fs::read_to_string(path).unwrap();
    assert!(
        text.is_empty() || text.ends_with('\n'),
        "the file ends inside a line"
    );
    text.lines().map(str::to_owned).collect()
}

fn get_line_number(line: &str) -> usize {
    assert_eq!(line.len(), LINE_BYTES - 1, "a line was cut: {line:?}");
    line["line ".len().."line ".len() + 8].parse().unwrap()
}

#[test]
fn log_rotates_at_the_limit_and_keeps_two_files() {
    let temp = TempDataFolder::create();
    let log_path = get_log_path(&temp);
    let mut log_file = LogFile::new(log_path.clone(), MAX_LOG_FILE_BYTES);
    let line_count = 3_500_000 / LINE_BYTES;

    for number in 0..line_count {
        write_line(&mut log_file, &build_numbered_line(number));
    }
    log_file.flush().unwrap();

    let mut names: Vec<String> = fs::read_dir(log_path.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["core.log", "core.log.1"]);
    let rotated_path = get_rotated_path(&log_path);
    for path in [&log_path, &rotated_path] {
        assert!(fs::metadata(path).unwrap().len() <= MAX_LOG_FILE_BYTES);
    }
    let newest = read_lines(&log_path);
    let older = read_lines(&rotated_path);
    assert_eq!(get_line_number(newest.last().unwrap()), line_count - 1);
    assert!(
        newest
            .iter()
            .chain(older.iter())
            .all(|line| get_line_number(line) < line_count)
    );
    assert!(get_line_number(older.last().unwrap()) < get_line_number(&newest[0]));
    assert_eq!(
        get_line_number(&newest[0]),
        get_line_number(older.last().unwrap()) + 1
    );
}

#[test]
fn rotation_keeps_the_log_inside_twice_the_limit_over_a_long_run() {
    let temp = TempDataFolder::create();
    let log_path = get_log_path(&temp);
    let mut log_file = LogFile::new(log_path.clone(), 1_000);

    for number in 0..500 {
        write_line(&mut log_file, &build_numbered_line(number));
    }

    let total = fs::metadata(&log_path).unwrap().len()
        + fs::metadata(get_rotated_path(&log_path)).unwrap().len();
    assert!(total <= 2_000);
}

#[test]
fn restart_continues_the_existing_file() {
    let temp = TempDataFolder::create();
    let log_path = get_log_path(&temp);
    let mut first = LogFile::new(log_path.clone(), MAX_LOG_FILE_BYTES);
    write_line(&mut first, "before the restart\n");
    drop(first);

    let mut second = LogFile::new(log_path.clone(), MAX_LOG_FILE_BYTES);
    write_line(&mut second, "after the restart\n");

    assert_eq!(
        fs::read_to_string(&log_path).unwrap(),
        "before the restart\nafter the restart\n"
    );
    assert!(!get_rotated_path(&log_path).exists());
}

#[test]
fn restart_counts_the_length_of_the_existing_file() {
    let temp = TempDataFolder::create();
    let log_path = get_log_path(&temp);
    fs::create_dir_all(log_path.parent().unwrap()).unwrap();
    let old_content = format!("{}\n", "o".repeat(990));
    fs::write(&log_path, &old_content).unwrap();

    let mut log_file = LogFile::new(log_path.clone(), 1_000);
    write_line(&mut log_file, &build_numbered_line(1));

    assert_eq!(
        fs::read_to_string(get_rotated_path(&log_path)).unwrap(),
        old_content
    );
    assert_eq!(
        fs::read_to_string(&log_path).unwrap(),
        build_numbered_line(1)
    );
}

#[test]
fn line_above_the_limit_is_written_once_and_does_not_loop() {
    let temp = TempDataFolder::create();
    let log_path = get_log_path(&temp);
    let mut log_file = LogFile::new(log_path.clone(), 100);
    let huge_line = format!("{}\n", "h".repeat(500));

    write_line(&mut log_file, &huge_line);

    assert_eq!(fs::read_to_string(&log_path).unwrap(), huge_line);
    assert!(!get_rotated_path(&log_path).exists());
}

#[test]
fn line_after_a_huge_one_moves_the_huge_one_to_the_rotated_file() {
    let temp = TempDataFolder::create();
    let log_path = get_log_path(&temp);
    let mut log_file = LogFile::new(log_path.clone(), 100);
    let huge_line = format!("{}\n", "h".repeat(500));
    write_line(&mut log_file, &huge_line);

    write_line(&mut log_file, "small\n");

    assert_eq!(
        fs::read_to_string(get_rotated_path(&log_path)).unwrap(),
        huge_line
    );
    assert_eq!(fs::read_to_string(&log_path).unwrap(), "small\n");
}

#[test]
fn log_that_cannot_be_opened_gives_an_error_and_recovers_when_the_obstacle_is_gone() {
    let temp = TempDataFolder::create();
    let log_path = get_log_path(&temp);
    fs::create_dir_all(&log_path).unwrap();
    let mut log_file = LogFile::new(log_path.clone(), MAX_LOG_FILE_BYTES);

    let failed = log_file.write(b"lost line\n");
    let failed_again = log_file.write(b"another lost line\n");
    fs::remove_dir(&log_path).unwrap();
    let recovered = log_file.write(b"kept line\n");

    assert!(failed.is_err());
    assert!(failed_again.is_err());
    assert_eq!(recovered.unwrap(), "kept line\n".len());
    assert_eq!(fs::read_to_string(&log_path).unwrap(), "kept line\n");
}

#[test]
fn flush_on_a_log_that_cannot_be_opened_does_not_panic() {
    let temp = TempDataFolder::create();
    let log_path = get_log_path(&temp);
    fs::create_dir_all(&log_path).unwrap();
    let mut log_file = LogFile::new(log_path, MAX_LOG_FILE_BYTES);

    let _ = log_file.write(b"lost line\n");
    let _ = log_file.flush();
}

#[test]
fn new_does_not_create_anything_before_the_first_write() {
    let temp = TempDataFolder::create();
    let log_path = get_log_path(&temp);

    let _log_file = LogFile::new(log_path.clone(), MAX_LOG_FILE_BYTES);

    assert!(!log_path.parent().unwrap().exists());
}

#[test]
fn rotation_that_cannot_rename_empties_the_current_file_so_the_cap_still_holds() {
    let temp = TempDataFolder::create();
    let log_path = get_log_path(&temp);
    let rotated_path = get_rotated_path(&log_path);
    // A folder with content in the place of the rotated file makes the rename fail.
    fs::create_dir_all(&rotated_path).unwrap();
    fs::write(rotated_path.join("obstacle"), b"x").unwrap();
    let mut log_file = LogFile::new(log_path.clone(), 250);

    for number in 0..10 {
        write_line(&mut log_file, &build_numbered_line(number));
    }

    assert!(fs::metadata(&log_path).unwrap().len() <= 250);
    let lines = read_lines(&log_path);
    assert_eq!(get_line_number(lines.last().unwrap()), 9);
}

#[test]
fn log_file_can_move_to_the_thread_that_writes() {
    fn assert_is_send<T: Send>() {}

    assert_is_send::<LogFile>();
}
