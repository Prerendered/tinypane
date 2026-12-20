# core/src/engine

The engine: one task that owns the layout, the latest draw lists and the frame, and
handles one message at a time. Features never call each other; they send the engine a
message and the engine calls the next feature.

- The only folder allowed to import from several `features/`.
- No locks around state: if two things need the same data, both go through the engine.
- A handler never blocks or waits on I/O; slow work runs elsewhere and reports back
  with a message.
- Not here: feature logic. A handler that grows past routing moves into its feature.
- Start-up, settings and the log live here; background tasks start through `spawn_task`,
  so a panic in one is logged and ends nothing else.
- `screen.rs` starts the screen thread and hands out its handle.
- `power.rs` passes sleep and wake-up on to the screen thread and holds up the sleep for at most
  1.8 s.
- Threads that may not wait (the screen thread, the main thread) reach the engine through
  `EnginePoster`, which hands the message to the engine's runtime and returns at once.
- `tray.rs` keeps the Tray icon in step with the Core.
- `quit.rs` holds the one order in which everything ends and its one time limit. A new part of
  the Core adds its step there, after the Screen. The menu's Quit does not go through the engine.
- `simulated_screen_control.rs` runs the Core with a developer's actions beside it, on one extra thread that exists only with `--at`.
