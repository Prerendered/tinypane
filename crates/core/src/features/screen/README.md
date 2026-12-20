# features/screen

Everything that touches the screen (glossary: Screen, Simulated screen, Screen transport, Frame, Tile, Dirty rect, Full redraw).

- The screen thread, the transport interface with its serial and simulated
  implementations, the revision A driver, and the tile differ.
- The only folder that may use the `serialport` crate, and the only code that writes
  to the port. One thread owns the port; each command is one write of its own.
- A port held by another program is reported as port busy. Nothing here looks up or
  closes other programs.
- Written from the protocol facts in `docs/screen-protocol.md`. No code from
  turing-smart-screen-python (GPL-3.0) is copied or translated.
- The Bring-up test lives here and talks to the port itself, as the Core does not run then.
- While the Core runs, the screen thread is the only holder of a transport. Everyone else
  publishes Frames and requests through `ScreenHandle` and never waits for a write.
- The start Frame has an edge line and four marks, one per corner: solid square top-left,
  ring top-right, plus bottom-left, stairs bottom-right.
- The screen thread searches by USB ids with growing delays and never gives up; while
  connected its only timer is the Recovery redraw, an unplug comes as a Plug event from Windows.
- `redraw_schedule.rs` holds every decision on going Dark, being lit and the Recovery redraw.
  While Dark the port is closed and nothing is drawn, searched or reported; `light_screen` is the
  only way out.
- `ScreenThread::darken_and_stop` makes the Screen Dark and stops the thread in one request, so a
  late wake-up cannot light it again. The Simulated screen can hang its writes, as a Screen
  that takes nothing more does.
- The command-line control of the Simulated screen (`simulated_screen_control.rs`, `picture_png.rs`) lives here until the Local API has routes for it.
