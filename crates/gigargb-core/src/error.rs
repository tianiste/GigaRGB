use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// No allowlisted controller is connected.
    NotFound,
    /// A Windows call failed. `op` names the call, `code` is GetLastError().
    Os { op: &'static str, code: u32 },
    /// The device-access thread is gone (should never happen).
    ServiceStopped,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotFound => write!(
                f,
                "RGB controller not found (ITE IT8297, VID 048D PID 8297). Is it connected?"
            ),
            Error::Os { op, code } => write!(f, "{op} failed (Windows error {code})"),
            Error::ServiceStopped => write!(f, "device thread stopped"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;
