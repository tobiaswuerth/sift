mod fault;
mod launch;

pub use crate::fault::StartFault;
#[cfg(not(windows))]
pub use crate::launch::{RUNTIME_TELEMETRY, TURNED_OFF, leave};
#[cfg(windows)]
pub use crate::launch::{end, retried};
pub use crate::launch::{spawn, start};
