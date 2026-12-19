// Covers the lock that keeps a second Core away.

use std::fs;

use tinypane_core::constants::data_folder::INSTANCE_LOCK_FILE_NAME;
use tinypane_core::platform::data_folder::DataFolder;
use tinypane_core::platform::instance_lock::{InstanceLock, InstanceLockError};

use crate::tools::temp_data_folder::TempDataFolder;

#[test]
fn second_acquire_of_the_same_folder_is_held() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    let _first = InstanceLock::acquire(&data_folder).unwrap();

    let second = InstanceLock::acquire(&data_folder);

    assert!(matches!(second, Err(InstanceLockError::Held)));
}

#[test]
fn lock_is_free_again_after_the_first_is_dropped() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    let first = InstanceLock::acquire(&data_folder).unwrap();
    drop(first);

    let second = InstanceLock::acquire(&data_folder);

    assert!(second.is_ok());
}

#[test]
fn a_held_lock_stays_held_after_a_refused_attempt() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    let _first = InstanceLock::acquire(&data_folder).unwrap();
    let _refused = InstanceLock::acquire(&data_folder);

    let third = InstanceLock::acquire(&data_folder);

    assert!(matches!(third, Err(InstanceLockError::Held)));
}

#[test]
fn two_spellings_of_one_folder_conflict() {
    let temp = TempDataFolder::create();
    let plain = DataFolder::open(&temp.path().join("a")).unwrap();
    let roundabout = DataFolder::open(&temp.path().join("a").join("..").join("a")).unwrap();
    let _first = InstanceLock::acquire(&plain).unwrap();

    let second = InstanceLock::acquire(&roundabout);

    assert!(matches!(second, Err(InstanceLockError::Held)));
}

#[test]
fn different_folders_do_not_conflict() {
    let temp = TempDataFolder::create();
    let one = DataFolder::open(&temp.path().join("one")).unwrap();
    let two = DataFolder::open(&temp.path().join("two")).unwrap();
    let _first = InstanceLock::acquire(&one).unwrap();

    let second = InstanceLock::acquire(&two);

    assert!(second.is_ok());
}

#[test]
fn lock_file_is_named_in_the_constant_and_survives_the_drop() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();

    drop(InstanceLock::acquire(&data_folder).unwrap());

    assert!(temp.path().join(INSTANCE_LOCK_FILE_NAME).is_file());
}

#[test]
fn lock_file_that_cannot_be_opened_is_an_io_error() {
    let temp = TempDataFolder::create();
    let data_folder = DataFolder::open(temp.path()).unwrap();
    fs::create_dir(temp.path().join(INSTANCE_LOCK_FILE_NAME)).unwrap();

    let result = InstanceLock::acquire(&data_folder);

    assert!(matches!(result, Err(InstanceLockError::Io { .. })));
}
