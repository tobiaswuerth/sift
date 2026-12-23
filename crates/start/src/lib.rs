mod fault;
mod launch;

pub use crate::fault::StartFault;
#[cfg(not(windows))]
pub use crate::launch::{RUNTIME_TELEMETRY, TURNED_OFF};
pub use crate::launch::{retried, spawn, start};
