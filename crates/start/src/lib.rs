mod fault;
mod searched;
#[cfg(windows)]
mod line;
#[cfg(unix)]
mod procs;
mod launch;
mod consulting;
mod drivers;

pub use crate::consulting::{Consulted, Consulting, consult, consult_beside};
pub use crate::drivers::{Prober, probers};
pub use crate::fault::StartFault;
pub use crate::launch::{
    AS_THE_DRIVER_LISTS, FloatsTaken, GPU_ORDER, GPU_SHOWN, NARROW_FLOATS, OnDevice, SystemMemory, Watched, await_end,
    memory, spawn, spawn_beside, spawn_on, start, watched,
};
#[cfg(not(windows))]
pub use crate::launch::{RUNTIME_TELEMETRY, TURNED_OFF, leave};
#[cfg(windows)]
pub use crate::launch::{attempts, end};
pub use crate::searched::{LibraryPath, SEARCH_PATH};
