# features/tray

Turns the core's state into what the Tray icon shows, as plain data (glossary: Tray icon).

- No Windows code here: `platform/` draws the icon and reports clicks. `engine/tray.rs`
  connects the two.
- Only the core's own words, a port name and page names appear in it, never text from a
  component, a push or an API request.
- No notifications, no animation, no timer.
- The menu always ends with Quit.
