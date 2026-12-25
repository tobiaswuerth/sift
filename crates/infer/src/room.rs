use std::ffi::OsString;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::gpu::{FreeListed, free_listed};
use sift_start::{Consulted, Consulting, Prober, StartFault, consult};

use crate::session::FreeMemory;

const ASKED: [&str; 2] = ["--query-gpu=memory.free,uuid", "--format=csv,noheader,nounits"];
const DRIVER_PATIENCE: Duration = Duration::from_secs(10);
const MOST_ANSWERED: usize = 16 << 10;
const NOBODY: &str = "this system has no program to ask";
const UNSAID: &str = "it names no free memory of the GPU that the runtime takes";
const NO_GPU_SHOWN: &str = "`CUDA_VISIBLE_DEVICES` shows the runtime no GPU";
const ORDER_UNKNOWN: &str = "this machine has several GPUs, and the runtime counts them in an order of its own: set \
                         `CUDA_DEVICE_ORDER` to `PCI_BUS_ID`, the order of the driver";

#[derive(Clone, Debug, Default)]
pub struct GpuAsked {
    pub drivers: Vec<Prober>,
    pub visible: Option<String>,
    pub ordered: bool,
}

fn failed(why: impl Into<String>) -> StartFault {
    StartFault::Failed(why.into())
}

fn ended(code: Option<i32>) -> String {
    code.map_or_else(|| String::from("no code"), |code| format!("the code {code}"))
}

impl GpuAsked {
    pub fn room(self, clock: Arc<dyn Clock>, tell: impl Fn(&StartFault) + Send + Sync + 'static) -> FreeMemory {
        Arc::new(move || match self.free(clock.as_ref()) {
            Ok(free) => Some(free),
            Err(fault) => {
                tell(&fault);
                None
            }
        })
    }

    pub fn free(&self, clock: &dyn Clock) -> Result<u64, StartFault> {
        let named = self.visible.as_deref().map(|visible| visible.split(',').next().unwrap_or_default().trim());
        if named.is_some_and(|named| named.is_empty() || named.starts_with('-')) {
            return Err(failed(NO_GPU_SHOWN));
        }
        let mut why = failed(NOBODY);
        for prober in &self.drivers {
            let deadline = Deadline::within(clock, DRIVER_PATIENCE);
            let consulting = Consulting { clock, deadline, most: MOST_ANSWERED };
            match consult(&prober.program, &ASKED.map(OsString::from), &consulting) {
                Ok(Consulted { code: Some(0), output }) => {
                    return self.chosen(&free_listed(&String::from_utf8_lossy(&output)), named);
                }
                Ok(Consulted { code, .. }) => why = failed(format!("it ended with {}", ended(code))),
                Err(fault) => why = fault,
            }
        }
        Err(why)
    }

    fn chosen(&self, listed: &[FreeListed], named: Option<&str>) -> Result<u64, StartFault> {
        let marked = named.filter(|named| !named.bytes().all(|letter| letter.is_ascii_digit()));
        if marked.is_none() && listed.len() > 1 && !self.ordered {
            return Err(failed(ORDER_UNKNOWN));
        }
        let numbered = |number: usize| named.is_none_or(|named| named == number.to_string());
        let card = marked.map_or_else(
            || listed.iter().enumerate().find(|(number, _)| numbered(*number)).map(|(_, card)| card),
            |mark| listed.iter().find(|card| card.mark.starts_with(mark)),
        );
        card.and_then(|card| card.free).ok_or_else(|| failed(UNSAID))
    }
}
