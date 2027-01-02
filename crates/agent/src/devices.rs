use std::ffi::OsString;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_plan::hosting::DevicePlace;
pub use sift_start::SystemMemory;
use sift_start::{Consulted, Consulting, Prober, StartFault, consult};

use crate::known::{CardsRead, DeviceRead, DevicesRead, SampleTaken};

const ASKED: [&str; 2] =
    ["--query-gpu=index,memory.total,memory.free,driver_version,name", "--format=csv,noheader,nounits"];
const DRIVER_PATIENCE: Duration = Duration::from_secs(10);
const MOST_ANSWERED: usize = 16 << 10;
const DRIVER_UNIT: u64 = 1 << 20;
const CARD_FIELDS: usize = 5;
const MEMORY_UNREAD: SystemMemory = SystemMemory { total: u64::MAX >> 1, free: u64::MAX >> 1 };
const MOST_OF_A_LINE: usize = 256;
const DRIVER_FAILED: &str = "the graphics driver failed";
const DRIVER_GONE: &str = "the program of the graphics driver is gone";
const DRIVER_LATE: &str = "the graphics driver did not answer in time";
const DRIVER_WORDY: &str = "the graphics driver said more than sift reads of it";
const PROCESSOR_NAME: &str = "the processor";

pub trait DeviceReader: Send {
    fn first(&mut self) -> DevicesRead;
    fn read(&mut self) -> DevicesRead;
}

pub type MemoryRead = Box<dyn Fn() -> Option<SystemMemory> + Send>;

#[derive(Clone, Copy, Default)]
struct AnswersHeard {
    ever: bool,
    missed: u32,
}

impl AnswersHeard {
    const fn take(&mut self) {
        *self = Self { ever: true, missed: 0 };
    }

    const fn miss(&mut self) {
        self.missed = self.missed.saturating_add(1);
    }

    const fn sample(self) -> SampleTaken {
        match self.missed {
            0 => SampleTaken::Fresh,
            1 => SampleTaken::Missed,
            _ => SampleTaken::Unread,
        }
    }
}

pub struct DriverReader {
    drivers: Vec<Prober>,
    memory: MemoryRead,
    clock: Arc<dyn Clock>,
    cards: Vec<DeviceRead>,
    driver: AnswersHeard,
    last: SystemMemory,
    system: AnswersHeard,
}

enum DriverSaid {
    Cards(Vec<DeviceRead>),
    Absent,
    Missed { why: String },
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
    let (driver, name) = (fields.next()?.trim().to_owned(), fields.next()?.trim().to_owned());
    Some(DeviceRead { place: DevicePlace::Card(number), name, driver, total, free })
}

fn first_line(output: &[u8]) -> Option<String> {
    let said = String::from_utf8_lossy(output);
    let line = said.lines().map(str::trim).find(|line| !line.is_empty())?;
    Some(line.chars().take(MOST_OF_A_LINE).collect())
}

fn cards_said(output: &[u8]) -> DriverSaid {
    let cards: Vec<DeviceRead> = String::from_utf8_lossy(output).lines().filter_map(card_listed).collect();
    let unlisted = first_line(output).filter(|_| cards.is_empty());
    let missed = |line| DriverSaid::Missed { why: format!("{DRIVER_FAILED}: {line}") };
    unlisted.map_or(DriverSaid::Cards(cards), missed)
}

fn failure_said(consulted: &Consulted) -> String {
    let code = consulted.code.map_or_else(|| "none".to_owned(), |code| code.to_string());
    let said =
        first_line(&consulted.output).map_or_else(|| format!(" with the code {code}"), |line| format!(": {line}"));
    format!("{DRIVER_FAILED}{said}")
}

impl DriverReader {
    #[must_use]
    pub fn new(drivers: Vec<Prober>, memory: MemoryRead, clock: Arc<dyn Clock>) -> Self {
        let (driver, system) = (AnswersHeard::default(), AnswersHeard::default());
        Self { drivers, memory, clock, cards: Vec::new(), driver, last: MEMORY_UNREAD, system }
    }

    fn asked(&self) -> DriverSaid {
        let gone = || DriverSaid::Missed { why: DRIVER_GONE.to_owned() };
        let mut missed = if self.cards.is_empty() { DriverSaid::Absent } else { gone() };
        for prober in &self.drivers {
            let deadline = Deadline::within(self.clock.as_ref(), DRIVER_PATIENCE);
            let consulting = Consulting { clock: self.clock.as_ref(), deadline, most: MOST_ANSWERED };
            let why = match consult(&prober.program, &ASKED.map(OsString::from), &consulting) {
                Ok(Consulted { code: Some(0), output }) => return cards_said(&output),
                Ok(failed) => failure_said(&failed),
                Err(StartFault::Late) => DRIVER_LATE.to_owned(),
                Err(StartFault::Wordy { .. }) => DRIVER_WORDY.to_owned(),
                Err(StartFault::Failed(_) | StartFault::Unsought { .. }) => continue,
            };
            missed = DriverSaid::Missed { why };
        }
        missed
    }

    fn read_cards(&mut self) -> CardsRead {
        let why = match self.asked() {
            DriverSaid::Cards(cards) => {
                self.cards = cards;
                None
            }
            DriverSaid::Absent => None,
            DriverSaid::Missed { why } => Some(why),
        };
        let Some(why) = why else {
            self.driver.take();
            return CardsRead::Done;
        };
        self.driver.miss();
        match self.driver.sample() {
            SampleTaken::Unread => CardsRead::Unanswered { why },
            SampleTaken::Fresh | SampleTaken::Missed if self.driver.ever => CardsRead::Missed,
            SampleTaken::Fresh | SampleTaken::Missed => CardsRead::Awaited,
        }
    }

    fn read_processor(&mut self) -> DeviceRead {
        match (self.memory)() {
            Some(memory) => {
                self.last = memory;
                self.system.take();
            }
            None if self.system.ever => self.system.miss(),
            None => {}
        }
        let unread = self.system.sample() == SampleTaken::Unread;
        let SystemMemory { total, free } = if unread { MEMORY_UNREAD } else { self.last };
        let (name, driver) = (PROCESSOR_NAME.to_owned(), String::new());
        DeviceRead { place: DevicePlace::Processor, name, driver, total, free }
    }
}

impl DeviceReader for DriverReader {
    fn first(&mut self) -> DevicesRead {
        let devices = vec![self.read_processor()];
        DevicesRead { devices, cards: CardsRead::Awaited, processor: SampleTaken::Missed }
    }

    fn read(&mut self) -> DevicesRead {
        let processor = self.read_processor();
        let cards = self.read_cards();
        let devices = self.cards.iter().cloned().chain(std::iter::once(processor)).collect();
        DevicesRead { devices, cards, processor: self.system.sample() }
    }
}
