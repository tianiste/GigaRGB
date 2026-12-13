use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The named allowlisted device isn't connected.
    NotFound(&'static str),
    /// A Windows call failed. `op` names the call, `code` is GetLastError().
    Os { op: &'static str, code: u32 },
    /// The device-access thread is gone (should never happen).
    ServiceStopped,
    /// The device answered, but not with success.
    Device(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotFound(name) => write!(f, "{name} not found. Is it connected?"),
            Error::Os { op, code } => write!(f, "{op} failed (Windows error {code})"),
            Error::ServiceStopped => write!(f, "device thread stopped"),
            Error::Device(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;
