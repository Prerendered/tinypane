// Why the Core ends.

/// What made the Core Quit. It only changes the log line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitReason {
    TrayIcon,
    /// Windows signs the user out, restarts or shuts down.
    SessionEnd,
    /// An installer needs the Core's files.
    Installer,
    /// Another program asked the Core's window to close.
    CloseMessage,
}
