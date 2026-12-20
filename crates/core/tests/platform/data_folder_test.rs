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

// File names that are not one plain name must be refused before anything is touched.

const REFUSED_NAMES: &[&str] = &[
    "",
    ".",
    "..",
    "../outside.json",
    "..\\outside.json",
    "sub/state.json",
    "sub\\state.json",
    "/state.json",
    "\\state.json",
    "C:state.json",
    "C:\\state.json",
    "C:/state.json",
    "\\\\server\\share\\state.json",
    "//server/share/state.json",
    "state.json:stream",
    "state.json::$DATA",
    "state\0.json",
    "state\n.json",
    "state\u{1}.json",
    "state\u{7f}.json",
];

fn assert_invalid_file_name<T: std::fmt::Debug>(result: Result<T, DataFolderError>, name: &str) {
    match result {
        Err(error) => {
            let text = format!("{error:?} / {error}");
            assert!(
                text.contains("InvalidFileName"),
                "{name:?} was refused for the wrong reason: {text}"
            );
        }
        Ok(value) => panic!("{name:?} was accepted: {value:?}"),
    }
}

/// A data folder inside a parent folder of the test's own, with a file beside it that an escape would reach.
fn data_folder_with_a_neighbour() -> (TempDataFolder, DataFolder) {
    let parent = TempDataFolder::create();
    let data_folder = DataFolder::open(&parent.path().join("data")).unwrap();
    fs::write(parent.path().join("outside.json"), b"neighbour").unwrap();
    (parent, data_folder)
}

#[test]
fn read_file_refuses_every_name_that_is_not_one_plain_name() {
    let (parent, data_folder) = data_folder_with_a_neighbour();
    fs::write(data_folder.path().join("state.json"), b"inside").unwrap();

    for name in REFUSED_NAMES {
        assert_invalid_file_name(data_folder.read_file(name, 100), name);
    }

    assert_eq!(
        fs::read(parent.path().join("outside.json")).unwrap(),
        b"neighbour"
    );
}

#[test]
fn read_file_does_not_hand_over_a_file_outside_the_data_folder() {
    let (_parent, data_folder) = data_folder_with_a_neighbour();

    let result = data_folder.read_file("../outside.json", 100);

    assert_invalid_file_name(result, "../outside.json");
}

#[test]
fn read_file_refuses_a_missing_file_with_a_bad_name_instead_of_giving_none() {
    let (_parent, data_folder) = data_folder_with_a_neighbour();

    let result = data_folder.read_file("..\\missing.json", 100);

    assert_invalid_file_name(result, "..\\missing.json");
}

#[test]
fn write_file_refuses_every_name_that_is_not_one_plain_name_and_touches_nothing() {
    let (parent, data_folder) = data_folder_with_a_neighbour();

    for name in REFUSED_NAMES {
        assert_invalid_file_name(data_folder.write_file(name, b"new"), name);
    }

    assert_eq!(fs::read_dir(data_folder.path()).unwrap().count(), 0);
    let mut beside: Vec<_> = fs::read_dir(parent.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    beside.sort();
    assert_eq!(beside, ["data", "outside.json"]);
    assert_eq!(
        fs::read(parent.path().join("outside.json")).unwrap(),
        b"neighbour"
    );
}

#[test]
fn write_file_does_not_replace_a_file_outside_the_data_folder() {
    let (parent, data_folder) = data_folder_with_a_neighbour();

    let result = data_folder.write_file("../outside.json", b"overwritten");

    assert_invalid_file_name(result, "../outside.json");
    assert_eq!(
        fs::read(parent.path().join("outside.json")).unwrap(),
        b"neighbour"
    );
}

#[test]
fn write_file_with_a_stream_name_does_not_create_the_file() {
    let (_parent, data_folder) = data_folder_with_a_neighbour();

    let result = data_folder.write_file("state.json:stream", b"hidden");

    assert_invalid_file_name(result, "state.json:stream");
    assert!(!data_folder.path().join("state.json").exists());
}

#[test]
fn rename_broken_file_refuses_every_name_that_is_not_one_plain_name_and_moves_nothing() {
    let (parent, data_folder) = data_folder_with_a_neighbour();
    fs::write(data_folder.path().join("state.json"), b"inside").unwrap();

    for name in REFUSED_NAMES {
        assert_invalid_file_name(data_folder.rename_broken_file(name), name);
    }

    assert_eq!(
        fs::read(data_folder.path().join("state.json")).unwrap(),
        b"inside"
    );
    assert_eq!(fs::read_dir(data_folder.path()).unwrap().count(), 1);
    assert_eq!(
        fs::read(parent.path().join("outside.json")).unwrap(),
        b"neighbour"
    );
}

#[test]
fn rename_broken_file_does_not_move_a_file_outside_the_data_folder() {
    let (parent, data_folder) = data_folder_with_a_neighbour();

    let result = data_folder.rename_broken_file("../outside.json");

    assert_invalid_file_name(result, "../outside.json");
    assert!(parent.path().join("outside.json").exists());
    assert!(
        !parent
            .path()
            .join(format!("outside.json{BROKEN_FILE_SUFFIX}"))
            .exists()
    );
}

#[test]
fn plain_names_in_use_still_work_through_all_three_functions() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();

    for name in ["settings.json", "core.lock", "state.json", "a b.json", "x"] {
        data_folder.write_file(name, b"ok").unwrap();
        assert_eq!(
            data_folder.read_file(name, 10).unwrap(),
            Some(b"ok".to_vec())
        );
        let moved = data_folder.rename_broken_file(name).unwrap();
        assert_eq!(fs::read(moved).unwrap(), b"ok");
    }
}
