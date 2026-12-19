// Covers reading and replacing files in a Data folder.

use std::fs;

use tinypane_core::constants::data_folder::{BROKEN_FILE_SUFFIX, TEMPORARY_FILE_SUFFIX};
use tinypane_core::platform::data_folder::{DataFolder, DataFolderError};

use crate::tools::temp_data_folder::TempDataFolder;

#[test]
fn open_creates_nested_folders_and_gives_an_absolute_path() {
    let temp = TempDataFolder::create();
    let nested = temp.path().join("a").join("b").join("c");

    let data_folder = DataFolder::open(&nested).unwrap();

    assert!(nested.is_dir());
    assert!(data_folder.path().is_absolute());
    assert_eq!(data_folder.path(), nested.as_path());
}

#[test]
fn open_accepts_a_folder_that_exists() {
    let temp = TempDataFolder::create();

    let data_folder = DataFolder::open(temp.path()).unwrap();

    assert_eq!(data_folder.path(), temp.path());
}

#[test]
fn open_fails_when_the_path_is_a_file() {
    let temp = TempDataFolder::create();
    let file_path = temp.path().join("a file");
    fs::write(&file_path, b"x").unwrap();

    let result = DataFolder::open(&file_path);

    assert!(matches!(result, Err(DataFolderError::Io { .. })));
}

#[test]
fn write_file_replaces_the_old_content_and_leaves_no_temporary_file() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    data_folder
        .write_file("state.json", b"old content that is longer")
        .unwrap();

    data_folder.write_file("state.json", b"new").unwrap();

    assert_eq!(fs::read(temp.path().join("state.json")).unwrap(), b"new");
    assert!(
        !temp
            .path()
            .join(format!("state.json{TEMPORARY_FILE_SUFFIX}"))
            .exists()
    );
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
}

#[test]
fn write_file_creates_a_file_that_was_not_there() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();

    data_folder.write_file("fresh.json", b"{}").unwrap();

    assert_eq!(fs::read(temp.path().join("fresh.json")).unwrap(), b"{}");
}

#[test]
fn write_file_writes_an_empty_file() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    data_folder.write_file("state.json", b"something").unwrap();

    data_folder.write_file("state.json", b"").unwrap();

    assert_eq!(fs::read(temp.path().join("state.json")).unwrap(), b"");
}

#[test]
fn write_file_onto_a_folder_fails_and_changes_nothing() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    let target = temp.path().join("state.json");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("inside"), b"kept").unwrap();

    let result = data_folder.write_file("state.json", b"new");

    assert!(result.is_err());
    assert!(target.is_dir());
    assert_eq!(fs::read(target.join("inside")).unwrap(), b"kept");
    assert!(
        !temp
            .path()
            .join(format!("state.json{TEMPORARY_FILE_SUFFIX}"))
            .exists()
    );
}

#[test]
fn read_file_gives_none_for_a_missing_file() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();

    let result = data_folder.read_file("missing.json", 100).unwrap();

    assert_eq!(result, None);
}

#[test]
fn read_file_gives_the_bytes_of_a_file_at_the_limit() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    fs::write(temp.path().join("ten.json"), b"0123456789").unwrap();

    let result = data_folder.read_file("ten.json", 10).unwrap();

    assert_eq!(result, Some(b"0123456789".to_vec()));
}

#[test]
fn read_file_refuses_a_file_one_byte_over_the_limit() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    fs::write(temp.path().join("eleven.json"), b"0123456789A").unwrap();

    let result = data_folder.read_file("eleven.json", 10);

    assert!(matches!(
        result,
        Err(DataFolderError::TooLarge { max_bytes: 10, .. })
    ));
}

#[test]
fn read_file_of_an_empty_file_gives_empty_bytes() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    fs::write(temp.path().join("empty.json"), b"").unwrap();

    let result = data_folder.read_file("empty.json", 10).unwrap();

    assert_eq!(result, Some(Vec::new()));
}

#[test]
fn read_file_of_a_folder_is_an_error() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    fs::create_dir(temp.path().join("state.json")).unwrap();

    let result = data_folder.read_file("state.json", 10);

    assert!(matches!(result, Err(DataFolderError::Io { .. })));
}

#[test]
fn rename_broken_file_keeps_the_bytes_under_the_broken_name() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    fs::write(temp.path().join("state.json"), b"bad bytes").unwrap();

    let new_path = data_folder.rename_broken_file("state.json").unwrap();

    assert_eq!(
        new_path,
        temp.path().join(format!("state.json{BROKEN_FILE_SUFFIX}"))
    );
    assert_eq!(fs::read(&new_path).unwrap(), b"bad bytes");
    assert!(!temp.path().join("state.json").exists());
}

#[test]
fn rename_broken_file_replaces_an_earlier_broken_copy() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    fs::write(
        temp.path().join(format!("state.json{BROKEN_FILE_SUFFIX}")),
        b"older",
    )
    .unwrap();
    fs::write(temp.path().join("state.json"), b"newer").unwrap();

    let new_path = data_folder.rename_broken_file("state.json").unwrap();

    assert_eq!(fs::read(new_path).unwrap(), b"newer");
}

#[test]
fn rename_broken_file_of_a_missing_file_is_an_error() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();

    let result = data_folder.rename_broken_file("missing.json");

    assert!(matches!(result, Err(DataFolderError::Io { .. })));
}
