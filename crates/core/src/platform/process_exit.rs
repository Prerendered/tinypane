// The last resort of a Quit: ending the process whatever its threads are doing.

/// How the Core ends its own process when a Quit runs out of time.
pub trait ProcessExit: Send + Sync {
    /// Ends this process at once with exit code 0, whatever its threads are doing. The last
    /// resort of a Quit.
    fn exit_now(&self);
}
