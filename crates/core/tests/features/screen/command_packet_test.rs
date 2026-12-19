// Checks the packing of Commands against the protocol table.

use tinypane_core::constants::screen::{
    DISPLAY_BITMAP_CODE, HELLO_CODE, SCREEN_HEIGHT, SCREEN_WIDTH,
};
use tinypane_core::features::screen::command_packet::{
    CommandPacketError, build_command, calculate_brightness_level, calculate_pixel_byte_count,
    is_inside_screen, pack_command, parse_area, parse_brightness_level, parse_command,
};
use tinypane_core::types::frame::DirtyRect;
use tinypane_core::types::screen::{Brightness, Command, CommandPacket};

fn rect(x: u16, y: u16, width: u16, height: u16) -> DirtyRect {
    DirtyRect {
        x,
        y,
        width,
        height,
    }
}

fn bitmap(x: u16, y: u16, end_x: u16, end_y: u16) -> CommandPacket {
    CommandPacket {
        command: Command::DisplayBitmap,
        x,
        y,
        end_x,
        end_y,
    }
}

fn brightness(percent: u8) -> Brightness {
    Brightness::from_percent(percent).unwrap()
}

const TABLE: [(DirtyRect, [u8; 6]); 3] = [
    (
        DirtyRect {
            x: 0,
            y: 0,
            width: 320,
            height: 480,
        },
        [0x00, 0x00, 0x04, 0xFD, 0xDF, 0xC5],
    ),
    (
        DirtyRect {
            x: 10,
            y: 10,
            width: 32,
            height: 32,
        },
        [0x02, 0x80, 0xA0, 0xA4, 0x29, 0xC5],
    ),
    (
        DirtyRect {
            x: 319,
            y: 479,
            width: 1,
            height: 1,
        },
        [0x4F, 0xDD, 0xF4, 0xFD, 0xDF, 0xC5],
    ),
];

#[test]
fn packing_matches_the_byte_table_of_the_protocol_document() {
    for (dirty_rect, expected) in TABLE {
        assert_eq!(
            build_command(Command::DisplayBitmap, dirty_rect),
            expected,
            "{dirty_rect:?}"
        );
    }
}

#[test]
fn parsing_then_reading_the_area_gives_each_table_rect_back() {
    for (dirty_rect, bytes) in TABLE {
        let packet = parse_command(&bytes).unwrap();
        assert_eq!(packet.command, Command::DisplayBitmap);
        assert_eq!(parse_area(packet), Ok(dirty_rect), "{dirty_rect:?}");
    }
}

#[test]
fn a_command_survives_packing_and_parsing_over_the_ten_bit_range() {
    let values = [0u16, 255, 256, 1023];
    let commands = [
        Command::ScreenOff,
        Command::ScreenOn,
        Command::SetBrightness,
        Command::DisplayBitmap,
    ];
    for command in commands {
        for x in values {
            for y in values {
                for end_x in values {
                    for end_y in values {
                        let packet = CommandPacket {
                            command,
                            x,
                            y,
                            end_x,
                            end_y,
                        };
                        assert_eq!(parse_command(&pack_command(packet)), Ok(packet));
                    }
                }
            }
        }
    }
}

#[test]
fn packing_cuts_each_field_to_ten_bits() {
    let packet = bitmap(1024 + 5, 2048 + 6, 4096 + 7, u16::MAX);
    let parsed = parse_command(&pack_command(packet)).unwrap();
    assert_eq!(parsed, bitmap(5, 6, 7, 1023));
}

#[test]
fn the_command_code_is_the_last_byte() {
    assert_eq!(pack_command(bitmap(1, 2, 3, 4))[5], DISPLAY_BITMAP_CODE);
}

#[test]
fn hello_packs_to_six_hello_codes_whatever_the_fields_hold() {
    let packet = CommandPacket {
        command: Command::Hello,
        x: 1,
        y: 2,
        end_x: 3,
        end_y: 4,
    };
    assert_eq!(pack_command(packet), [HELLO_CODE; 6]);
}

#[test]
fn hello_parses_back_with_zero_fields() {
    assert_eq!(
        parse_command(&[HELLO_CODE; 6]),
        Ok(CommandPacket {
            command: Command::Hello,
            x: 0,
            y: 0,
            end_x: 0,
            end_y: 0
        })
    );
}

#[test]
fn hello_code_with_any_other_byte_is_malformed() {
    for bytes in [
        [1, 2, 3, 4, 5, HELLO_CODE],
        [HELLO_CODE, 0, 0, 0, 0, HELLO_CODE],
        [
            HELLO_CODE, HELLO_CODE, HELLO_CODE, HELLO_CODE, 0, HELLO_CODE,
        ],
        [
            0, HELLO_CODE, HELLO_CODE, HELLO_CODE, HELLO_CODE, HELLO_CODE,
        ],
    ] {
        assert_eq!(
            parse_command(&bytes),
            Err(CommandPacketError::MalformedHello),
            "{bytes:?}"
        );
    }
}

#[test]
fn a_wrong_number_of_bytes_is_a_wrong_length() {
    for length in [0usize, 5, 7, 12] {
        let bytes = vec![DISPLAY_BITMAP_CODE; length];
        assert_eq!(
            parse_command(&bytes),
            Err(CommandPacketError::WrongLength { actual: length })
        );
    }
}

#[test]
fn an_unknown_code_is_named_in_the_error() {
    for code in [0u8, 101, 102, 121, 255] {
        assert_eq!(
            parse_command(&[0, 0, 0, 0, 0, code]),
            Err(CommandPacketError::UnknownCommand { code }),
            "code {code}"
        );
    }
}

#[test]
fn an_area_that_ends_before_it_starts_is_outside_the_screen() {
    let packet = bitmap(10, 10, 5, 20);
    assert_eq!(
        parse_area(packet),
        Err(CommandPacketError::AreaOutsideScreen {
            x: 10,
            y: 10,
            end_x: 5,
            end_y: 20
        })
    );
    assert!(parse_area(bitmap(10, 10, 20, 5)).is_err());
}

#[test]
fn an_area_ending_at_the_width_or_the_height_is_outside_the_screen() {
    assert_eq!(
        parse_area(bitmap(0, 0, 320, 479)),
        Err(CommandPacketError::AreaOutsideScreen {
            x: 0,
            y: 0,
            end_x: 320,
            end_y: 479
        })
    );
    assert!(parse_area(bitmap(0, 0, 319, 480)).is_err());
}

#[test]
fn an_area_of_one_pixel_is_read_as_one_pixel() {
    assert_eq!(parse_area(bitmap(7, 9, 7, 9)), Ok(rect(7, 9, 1, 1)));
}

#[test]
fn an_area_with_no_size_is_not_inside_the_screen() {
    assert!(!is_inside_screen(rect(0, 0, 0, 10)));
    assert!(!is_inside_screen(rect(0, 0, 10, 0)));
}

#[test]
fn an_area_one_pixel_too_far_right_or_down_is_not_inside_the_screen() {
    assert!(!is_inside_screen(rect(1, 0, SCREEN_WIDTH, 1)));
    assert!(!is_inside_screen(rect(0, 1, 1, SCREEN_HEIGHT)));
    assert!(!is_inside_screen(rect(SCREEN_WIDTH, 0, 1, 1)));
    assert!(!is_inside_screen(rect(0, SCREEN_HEIGHT, 1, 1)));
}

#[test]
fn the_largest_values_are_not_inside_the_screen_and_do_not_panic() {
    let max = u16::MAX;
    assert!(!is_inside_screen(rect(max, max, max, max)));
    assert!(!is_inside_screen(rect(max, 0, 1, 1)));
    assert!(!is_inside_screen(rect(0, 0, max, 1)));
    assert!(!is_inside_screen(rect(1, 1, max, max)));
}

#[test]
fn the_full_screen_and_its_last_pixel_are_inside_the_screen() {
    assert!(is_inside_screen(rect(0, 0, SCREEN_WIDTH, SCREEN_HEIGHT)));
    assert!(is_inside_screen(rect(
        SCREEN_WIDTH - 1,
        SCREEN_HEIGHT - 1,
        1,
        1
    )));
}

#[test]
fn building_a_command_never_panics_on_zero_or_largest_values() {
    let max = u16::MAX;
    for dirty_rect in [
        rect(0, 0, 0, 0),
        rect(max, max, max, max),
        rect(0, 0, max, max),
        rect(max, max, 0, 0),
        rect(0, max, 0, max),
    ] {
        let bytes = build_command(Command::DisplayBitmap, dirty_rect);
        assert_eq!(bytes[5], DISPLAY_BITMAP_CODE);
    }
}

#[test]
fn the_pixel_byte_count_is_width_times_height_times_two() {
    assert_eq!(
        calculate_pixel_byte_count(rect(0, 0, SCREEN_WIDTH, SCREEN_HEIGHT)),
        307_200
    );
    assert_eq!(calculate_pixel_byte_count(rect(10, 10, 32, 32)), 2048);
    assert_eq!(calculate_pixel_byte_count(rect(0, 0, 1, 1)), 2);
    assert_eq!(calculate_pixel_byte_count(rect(0, 0, 0, 5)), 0);
}

#[test]
fn brightness_zero_is_level_255_and_a_hundred_is_level_0() {
    assert_eq!(calculate_brightness_level(brightness(0)), 255);
    assert_eq!(calculate_brightness_level(brightness(100)), 0);
}

#[test]
fn brightness_fifty_is_level_127_or_128() {
    let level = calculate_brightness_level(brightness(50));
    assert!(level == 127 || level == 128, "{level}");
}

#[test]
fn the_level_never_rises_as_brightness_rises() {
    let mut previous = calculate_brightness_level(brightness(0));
    for percent in 1..=100 {
        let level = calculate_brightness_level(brightness(percent));
        assert!(level <= previous, "{percent}: {level} > {previous}");
        previous = level;
    }
}

#[test]
fn every_brightness_comes_back_from_its_level() {
    for percent in 0..=100 {
        let original = brightness(percent);
        let level = u16::from(calculate_brightness_level(original));
        assert_eq!(parse_brightness_level(level), Ok(original), "{percent}");
    }
}

#[test]
fn every_level_up_to_255_is_a_brightness() {
    for level in 0..=255u16 {
        assert!(parse_brightness_level(level).is_ok(), "{level}");
    }
}

#[test]
fn a_level_above_255_is_out_of_range() {
    assert_eq!(
        parse_brightness_level(256),
        Err(CommandPacketError::BrightnessLevelOutOfRange { level: 256 })
    );
}

#[test]
fn brightness_accepts_zero_and_a_hundred() {
    assert_eq!(Brightness::from_percent(0).unwrap().percent(), 0);
    assert_eq!(Brightness::from_percent(100).unwrap().percent(), 100);
}

#[test]
fn brightness_rejects_more_than_a_hundred() {
    for percent in [101u8, 255] {
        let error = Brightness::from_percent(percent).unwrap_err();
        assert_eq!(error.percent, percent);
        assert!(error.to_string().contains(&percent.to_string()));
    }
}
