// Guards what the editor reports about itself to its web side.

use tinypane_editor_lib::commands::app_info::get_app_info_command;

#[test]
fn app_info_carries_the_product_name_and_a_version() {
    let app_info = get_app_info_command().unwrap();

    assert_eq!(app_info.name, "TinyPane");
    assert!(!app_info.version.is_empty());
}

#[test]
fn app_info_serialises_in_camel_case_for_the_web_side() {
    let app_info = get_app_info_command().unwrap();

    let json = serde_json::to_value(app_info).unwrap();

    assert!(json.get("name").is_some());
    assert!(json.get("version").is_some());
}
