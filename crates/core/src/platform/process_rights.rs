// Tells whether the Core was started with administrator rights.

/// Behind a trait so a test can pretend to be an administrator.
pub trait ProcessRights: Send + Sync {
    /// True when the Administrators group is enabled in this process's token.
    fn is_admin(&self) -> std::io::Result<bool>;
}
