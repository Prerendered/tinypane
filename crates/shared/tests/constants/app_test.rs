// Guards the product name other processes build paths and prompts from.

use tinypane_shared::constants::app::APP_NAME;

#[test]
fn app_name_is_a_valid_folder_name() {
    assert!(!APP_NAME.is_empty());
    assert!(
        APP_NAME
            .chars()
            .all(|character| character.is_ascii_alphanumeric())
    );
}
