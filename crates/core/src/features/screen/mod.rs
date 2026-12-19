// Owns the USB port: finds the screen, speaks its protocol and sends only the pixels that changed.

pub mod bring_up_conversation;
pub mod bring_up_pictures;
pub mod bring_up_report;
pub mod bring_up_test;
pub mod bring_up_unplug;
pub mod command_packet;
pub mod dark_screen;
pub mod frame_sender;
pub mod native_frame;
pub mod picture_png;
pub mod redraw_schedule;
pub mod revision_a_driver;
pub mod screen_connector;
pub mod screen_driver;
pub mod screen_search;
pub mod screen_thread;
pub mod screen_transport;
pub mod serial_transport;
pub mod simulated_screen;
pub mod simulated_screen_control;
pub mod simulated_screen_state;
pub mod start_frame;
pub mod tile_differ;
pub mod time_limited_transport;
