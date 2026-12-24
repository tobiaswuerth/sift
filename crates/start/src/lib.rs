mod fault;
mod searched;
mod launch;
mod consulting;

pub use crate::consulting::{Consulted, Consulting, consult};
pub use crate::fault::StartFault;
#[cfg(not(windows))]
pub use crate::launch::{RUNTIME_TELEMETRY, TURNED_OFF, leave};
#[cfg(windows)]
pub use crate::launch::{attempts, end};
pub use crate::launch::{await_end, spawn, spawn_beside, start};
pub use crate::searched::{LibraryPath, SEARCH_PATH};
