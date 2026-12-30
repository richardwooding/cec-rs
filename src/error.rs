use std::fmt;
use std::io;

/// Errors returned by this crate.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The platform has no Linux CEC framework.
    Unsupported,
    /// A system call on the CEC device failed.
    Io {
        /// What was being done, e.g. `"set log addrs"`.
        context: &'static str,
        /// The underlying OS error.
        source: io::Error,
    },
    /// The adapter reported an error or hang-up (e.g. it was unplugged).
    Device,
    /// A frame with no bytes was decoded.
    EmptyMessage,
    /// A frame is longer than the 16 bytes CEC allows.
    MessageTooLong(usize),
    /// A message has operands but no opcode.
    OperandsWithoutOpcode,
}

impl Error {
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn io(context: &'static str, source: io::Error) -> Self {
        Error::Io { context, source }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Unsupported => f.write_str("cec: only supported on Linux"),
            Error::Io { context, source } => write!(f, "cec: {context}: {source}"),
            Error::Device => f.write_str("cec: device error"),
            Error::EmptyMessage => f.write_str("cec: empty message"),
            Error::MessageTooLong(n) => write!(f, "cec: message too long ({n} bytes)"),
            Error::OperandsWithoutOpcode => f.write_str("cec: operands without opcode"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}
