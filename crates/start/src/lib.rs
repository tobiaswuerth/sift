mod fault;
mod launch;

pub use crate::fault::StartFault;
#[cfg(windows)]
pub use crate::launch::end;
#[cfg(not(windows))]
pub use crate::launch::{RUNTIME_TELEMETRY, TURNED_OFF, leave};
pub use crate::launch::{retried, spawn, start};
