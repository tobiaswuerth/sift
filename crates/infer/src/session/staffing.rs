use std::num::NonZeroU32;

use sift_core::num::at;
use sift_model::libraries::ModelRoute;
use sift_sched::pool::cores;

use super::Runtime;

#[must_use]
pub const fn threads(runtime: &Runtime) -> usize {
    runtime.threads
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Staffing {
    pub most: Option<NonZeroU32>,
}

impl Staffing {
    #[must_use]
    pub fn staff(self, runtime: &Runtime) -> Runtime {
        runtime.staffed(self.most.map_or_else(cores, |most| at(most.get()).min(cores())))
    }

    #[must_use]
    pub fn told(self, route: ModelRoute, device: &str, runtime: &Runtime) -> String {
        let limited = route == ModelRoute::Cpu && self.most.is_some();
        if limited { format!("{device} (threads: {})", threads(runtime)) } else { device.to_owned() }
    }
}
