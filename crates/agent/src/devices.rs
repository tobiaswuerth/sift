use std::ffi::OsString;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_plan::hosting::DevicePlace;
pub use sift_start::SystemMemory;
use sift_start::{Consulted, Consulting, Prober, StartFault, consult};

use crate::known::DeviceRead;

const ASKED: [&str; 2] = ["--query-gpu=index,memory.total,memory.free,name", "--format=csv,noheader,nounits"];
const DRIVER_PATIENCE: Duration = Duration::from_secs(10);
const MOST_ANSWERED: usize = 16 << 10;
const DRIVER_UNIT: u64 = 1 << 20;
const CARD_FIELDS: usize = 4;
const MEMORY_UNREAD: SystemMemory = SystemMemory { total: u64::MAX >> 1, free: u64::MAX >> 1 };
const PROCESSOR_NAME: &str = "the processor";

pub trait DeviceReader: Send {
    fn read(&mut self) -> Vec<DeviceRead>;
}

pub type MemoryRead = Box<dyn Fn() -> Option<SystemMemory> + Send>;

pub struct DriverReader {
    drivers: Vec<Prober>,
    memory: MemoryRead,
    clock: Arc<dyn Clock>,
    cards: Vec<DeviceRead>,
    last: SystemMemory,
}

fn whole(digits: &str) -> Option<u64> {
    digits.trim().parse().ok()
}

#[must_use]
pub fn card_listed(line: &str) -> Option<DeviceRead> {
    let mut fields = line.splitn(CARD_FIELDS, ',');
    let number = u32::try_from(whole(fields.next()?)?).ok()?;
    let total = whole(fields.next()?)?.checked_mul(DRIVER_UNIT)?;
    let free = whole(fields.next()?)?.checked_mul(DRIVER_UNIT)?;
    Some(DeviceRead { place: DevicePlace::Card(number), name: fields.next()?.trim().to_owned(), total, free })
}

impl DriverReader {
    #[must_use]
    pub fn new(drivers: Vec<Prober>, memory: MemoryRead, clock: Arc<dyn Clock>) -> Self {
        Self { drivers, memory, clock, cards: Vec::new(), last: MEMORY_UNREAD }
    }

    fn listed(&self) -> Option<Vec<DeviceRead>> {
        let mut absent = true;
        for prober in &self.drivers {
            let deadline = Deadline::within(self.clock.as_ref(), DRIVER_PATIENCE);
            let consulting = Consulting { clock: self.clock.as_ref(), deadline, most: MOST_ANSWERED };
            match consult(&prober.program, &ASKED.map(OsString::from), &consulting) {
                Ok(Consulted { code: Some(0), output }) => {
                    let said = String::from_utf8_lossy(&output);
                    let cards: Vec<DeviceRead> = said.lines().filter_map(card_listed).collect();
                    let unread = cards.is_empty() && said.lines().any(|line| !line.trim().is_empty());
                    return (!unread).then_some(cards);
                }
                Ok(_) | Err(StartFault::Late | StartFault::Wordy { .. }) => absent = false,
                Err(StartFault::Failed(_) | StartFault::Unsought { .. }) => {}
            }
        }
        (absent && self.cards.is_empty()).then(Vec::new)
    }
}

impl DeviceReader for DriverReader {
    fn read(&mut self) -> Vec<DeviceRead> {
        self.last = (self.memory)().unwrap_or(self.last);
        let SystemMemory { total, free } = self.last;
        if let Some(cards) = self.listed() {
            self.cards = cards;
        }
        let mut devices = self.cards.clone();
        devices.push(DeviceRead { place: DevicePlace::Processor, name: PROCESSOR_NAME.to_owned(), total, free });
        devices
    }
}
