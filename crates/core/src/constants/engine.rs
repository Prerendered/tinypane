// Limits and names of the Engine.

/// Room for a burst; bounded so a flood cannot grow memory.
pub const ENGINE_QUEUE_CAPACITY: usize = 64;

/// Shown in panic log lines.
pub const ENGINE_THREAD_NAME: &str = "engine";
