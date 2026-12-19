# features/compositor

Drawing (glossary: Draw list, Draw op, Frame, Cell rect).

- Renders each component's draw list, clipped to its cell rect, with tiny-skia and
  cosmic-text, then converts to the screen's own RGB565.
- The frame it produces is the one the screen thread sends and the one the preview
  shows; there is no second renderer.
- A draw list comes from the component host and is untrusted: it is validated before
  anything is drawn.
- Not here: deciding what is on a page (`layout`) or sending pixels (`screen`).
