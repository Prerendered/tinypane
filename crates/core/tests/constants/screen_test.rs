// Guards the marking of protocol values nobody has seen on a real Screen yet.

use tinypane_core::constants::quit::QUIT_DEADLINE;
use tinypane_core::constants::screen::{SCREEN_STOP_LIMIT, SCREEN_WRITE_TIMEOUT};

const SOURCE: &str = include_str!("../../src/constants/screen.rs");

/// Confirming a fact on hardware means removing its name here and `UNCONFIRMED` from its comment.
const UNCONFIRMED_CONSTANTS: [&str; 15] = [
    "SCREEN_VENDOR_ID",
    "SCREEN_PRODUCT_ID",
    "SCREEN_BAUD_RATE",
    "COMMAND_PACKET_BYTES",
    "HELLO_CODE",
    "SCREEN_OFF_CODE",
    "SCREEN_ON_CODE",
    "SET_BRIGHTNESS_CODE",
    "DISPLAY_BITMAP_CODE",
    "HELLO_REPLY",
    "HELLO_REPLY_TIMEOUT",
    "DARKEST_BRIGHTNESS_LEVEL",
    "END_CORNER_OFFSET",
    "PIXEL_CHUNK_BYTES",
    "LINK_BYTES_PER_SECOND",
];

/// The `///` lines right above `pub const <name>:`, joined.
fn doc_block_of(name: &str) -> String {
    let lines: Vec<&str> = SOURCE.lines().collect();
    let declaration = format!("pub const {name}:");
    let index = lines
        .iter()
        .position(|line| line.starts_with(&declaration))
        .unwrap_or_else(|| panic!("{name} is not declared in constants/screen.rs"));
    let mut block = Vec::new();
    for line in lines[..index].iter().rev() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("///") {
            block.push(trimmed);
        } else if !trimmed.starts_with("#[") {
            break;
        }
    }
    block.reverse();
    block.join("\n")
}

#[test]
fn every_unconfirmed_constant_says_unconfirmed_in_its_doc_comment() {
    for name in UNCONFIRMED_CONSTANTS {
        assert!(
            doc_block_of(name).contains("UNCONFIRMED"),
            "{name} has no UNCONFIRMED in its doc comment"
        );
    }
}

#[test]
fn every_unconfirmed_constant_points_to_the_protocol_document() {
    for name in UNCONFIRMED_CONSTANTS {
        assert!(
            doc_block_of(name).contains("docs/screen-protocol.md"),
            "{name} does not name docs/screen-protocol.md in its doc comment"
        );
    }
}

#[test]
fn the_screen_size_is_not_marked_unconfirmed() {
    for name in ["SCREEN_WIDTH", "SCREEN_HEIGHT", "BYTES_PER_PIXEL"] {
        assert!(!doc_block_of(name).contains("UNCONFIRMED"), "{name}");
    }
}

#[test]
fn the_source_never_mentions_the_serial_port_library() {
    assert!(!SOURCE.contains("serialport"));
}

#[test]
fn the_stop_limit_is_longer_than_the_write_timeout() {
    assert!(SCREEN_STOP_LIMIT > SCREEN_WRITE_TIMEOUT);
}

#[test]
fn the_stop_limit_is_shorter_than_the_quit_deadline() {
    assert!(SCREEN_STOP_LIMIT < QUIT_DEADLINE);
}
