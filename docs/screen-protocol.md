# Screen protocol (revision A)

The facts TinyPane's driver is written from. The screen is the Turmo 3.5" USB panel, the
same hardware family as the "Turing Smart Screen 3.5" revision A": 320×480 pixels, USB
serial, 16-bit colour.

## Provenance

TinyPane's driver is written from the protocol facts below — byte values, packet layouts
and timings. No code is copied or translated from
[turing-smart-screen-python](https://github.com/mathoudebine/turing-smart-screen-python)
(GPL-3.0). Contributors: keep it that way. Read that project's documentation for facts if
you must, never paste or port its source.

## Status of each fact

`confirmed` means seen working on a real screen by this project's bring-up test.
`unconfirmed` means taken from public descriptions and not yet seen on a real screen.
**Nothing is confirmed yet.** The simulated screen implements every row as written, so a
passing test proves the driver matches this table, not that the table matches the hardware.
When the bring-up test confirms or corrects a row, update the row, the constant's doc
comment, and the simulated screen in the same change.

| # | Fact | Status |
|---|---|---|
| 1 | The screen is a USB serial (CDC) port with vendor id `0x1A86`, product id `0x5722`, serial string `USB35INCHIPSV2` | unconfirmed (matches the id Windows recorded for the target screen) |
| 2 | The baud rate is ignored; 115200 is a safe value | unconfirmed |
| 3 | A command is 6 bytes: four 10-bit values `x, y, ex, ey` packed big-end first into bytes 0–4, then the command code in byte 5 | unconfirmed |
| 4 | Each command must be one USB write of its own. A command glued to other bytes in the same write is lost and the screen stops responding until it is power-cycled | unconfirmed |
| 5 | `HELLO` (69): six bytes of 69; the 3.5" screen answers six bytes of `0x01` (some 3.5" units do not answer) | unconfirmed |
| 6 | `SET_BRIGHTNESS` (110): the level goes in `x`; 0 is brightest, 255 is darkest | unconfirmed |
| 7 | `SCREEN_OFF` (108) and `SCREEN_ON` (109) switch the backlight | unconfirmed |
| 8 | `RESET` (101) restarts the screen; the port may come back under another name after about 5 s | unconfirmed |
| 9 | `DISPLAY_BITMAP` (197): `x, y` is the top-left pixel, `ex, ey` the bottom-right pixel, followed by `width × height` pixels | unconfirmed |
| 10 | **End corner is inclusive**: `ex = x + width − 1`, `ey = y + height − 1` | **unconfirmed — bring-up item** |
| 11 | **Colour order**: each pixel is RGB565 (`rrrrrggg gggbbbbb`), sent low byte first | **unconfirmed — bring-up item** |
| 12 | Pixels are sent row by row, top to bottom, left to right | unconfirmed |
| 13 | The link carries about 220 KB/s: a full frame takes about 1.4 s | unconfirmed (to be measured) |
| 14 | **Orientation codes** for `SET_ORIENTATION` (121): 0 portrait, 1 reverse portrait, 2 landscape, 3 reverse landscape, sent as a 16-byte packet | **unconfirmed — and not used**: TinyPane leaves the screen in its native portrait and rotates frames itself |
| 15 | `CLEAR` (102) clears to white and only works in portrait | unconfirmed — not used |
| 16 | How pixel data may be split across writes (any size, or a required chunk size) | **unconfirmed — bring-up item** |
| 17 | Line settings: 8 data bits, no parity, 1 stop bit, no flow control, DTR on, RTS off | unconfirmed |

### Command packing

```
byte 0 = x >> 2
byte 1 = ((x & 3) << 6) | (y >> 4)
byte 2 = ((y & 15) << 4) | (ex >> 6)
byte 3 = ((ex & 63) << 2) | (ey >> 8)
byte 4 = ey & 255
byte 5 = command code
```

## The bring-up test

Run once on a real screen, with the vendor app closed, before anything is built on these
facts: set brightness to 50 %, fill the screen red, then draw a 32×32 blue square at
(10, 10). A square of the right colour, size and place confirms rows 3, 4, 9, 10, 11 and 12.

The command walks through nine steps, asks after each what the screen shows, and ends with a
report to paste back. In the repo folder, in PowerShell or a VS Code terminal (not "Run as
administrator"):

```
cargo build -p tinypane-core
.\target\debug\tinypane-core.exe bring-up-test
```

It needs the debug build: the release exe has no console, shares the keyboard with the shell and
refuses. `TINYPANE_SCREEN=simulated` runs it on the Simulated screen instead, which says nothing
about a real one.

1. Red picture: the whole screen turns red; the link speed is measured. The time ends when the
   port took the last write, so bytes the driver still holds are not counted.
2. Blue square: a 32×32 square at (10, 10).
3. Dark and back: the backlight goes off for 3 seconds, then on.
4. Straight lines: black and white columns under a green bar; slanted lines mean a wrong end corner.
5. Brightness: bright, then dim, then medium.
6. PC sleep: whether the open port survives the PC's sleep.
7. Other write sizes: fills with pixel writes of 64 bytes, 16384 bytes and the whole picture.
8. Picture cut off half-way: what brings the screen back, opening the port again or a replug.
9. Unplug while drawing: how an unplug shows. It comes last, as it power-cycles the screen.

| Rows | Confirmed when |
|---|---|
| 1 | the screen was found (the two ids; the serial string is not read) |
| 2, 17 | Red picture is right (115200 and the line settings, DTR on included, work) |
| 3, 9, 11, 12 | Red picture, Blue square and Straight lines are right |
| 4 | the same: commands and pixels sent as separate writes arrived separately. What a glued command does is not tried |
| 5 | HELLO reply |
| 6 / 7 | Brightness / Dark and back |
| 10 | Straight lines are not slanted |
| 13 | Link speed. Its time ends when the port took the last write, so bytes the driver still holds are not counted |
| 16 | the Write size lines |
