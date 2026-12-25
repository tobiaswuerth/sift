use std::fmt;

const MEMORY_UNIT: u64 = 1 << 20;
const BASE_TEN: u32 = 10;
const FIELDS: usize = 4;
const TENTH: u64 = 100_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gpu {
    pub name: String,
    pub driver: String,
    pub memory: u64,
    pub generation: String,
    pub hosted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Misfit {
    Waiting(&'static str),
    Hosted,
    Generation(String),
    Driver { has: String, needs: &'static str },
    Memory { has: u64, needs: u64 },
    Room { free: u64, needs: u64, beside: u64 },
}

fn shown(tenths: u64) -> String {
    format!("{}.{} GB", tenths / 10, tenths % 10)
}

#[must_use]
pub fn gigabytes(bytes: u64) -> String {
    shown(bytes.div_ceil(TENTH))
}

fn whole(digits: &str) -> Option<u64> {
    let grown = |value: u64, digit: char| {
        value.checked_mul(u64::from(BASE_TEN))?.checked_add(u64::from(digit.to_digit(BASE_TEN)?))
    };
    digits.chars().try_fold(0, grown).filter(|_| !digits.is_empty())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FreeListed {
    pub free: Option<u64>,
    pub mark: String,
}

#[must_use]
pub fn free_listed(said: &str) -> Vec<FreeListed> {
    let card = |line: &str| {
        let (free, mark) = line.split_once(',')?;
        let free = whole(free.trim()).and_then(|units| units.checked_mul(MEMORY_UNIT));
        Some(FreeListed { free, mark: mark.trim().to_owned() })
    };
    said.lines().filter_map(card).collect()
}

fn generation(capability: &str) -> Option<String> {
    let (major, minor) = capability.split_once('.')?;
    let numbers = [major, minor].into_iter().all(|part| whole(part).is_some());
    numbers.then(|| format!("sm{major}{minor}"))
}

fn steps(version: &str) -> Vec<u64> {
    version.split('.').map(|step| whole(step).unwrap_or_default()).collect()
}

impl Gpu {
    #[must_use]
    pub fn listed(line: &str) -> Option<Self> {
        let mut fields = line.trim().rsplitn(FIELDS, ',').map(str::trim);
        let generation = generation(fields.next()?)?;
        let memory = whole(fields.next()?)?.checked_mul(MEMORY_UNIT)?;
        let driver = fields.next()?.to_owned();
        let name = fields.next()?.to_owned();
        Some(Self { name, driver, memory, generation, hosted: false })
    }

    pub(crate) fn drives(&self, needs: &'static str) -> Result<(), Misfit> {
        let behind = steps(&self.driver) < steps(needs);
        if behind { Err(Misfit::Driver { has: self.driver.clone(), needs }) } else { Ok(()) }
    }

    pub(crate) const fn holds(&self, needs: u64) -> Result<(), Misfit> {
        if self.memory < needs { Err(Misfit::Memory { has: self.memory, needs }) } else { Ok(()) }
    }

    pub(crate) fn belongs(&self, generations: &[&str]) -> Result<(), Misfit> {
        let known = generations.contains(&self.generation.as_str());
        if known { Ok(()) } else { Err(Misfit::Generation(self.name.clone())) }
    }
}

impl fmt::Display for Misfit {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Waiting(why) => to.write_str(why),
            Self::Hosted => to.write_str("it does not run in Linux under Windows"),
            Self::Generation(name) => write!(to, "it does not run on the {name}"),
            Self::Driver { has, needs } => {
                write!(to, "the GPU's driver is {has}, and it needs {needs} or a newer one")
            }
            Self::Memory { has, needs } => {
                write!(to, "the GPU has {} of memory, and it needs {}", shown(has / TENTH), gigabytes(*needs))
            }
            Self::Room { free, needs, beside } => {
                let (needs, beside, free) = (gigabytes(*needs), gigabytes(*beside), shown(free / TENTH));
                write!(
                    to,
                    "it needs {needs} of the GPU's memory with {beside} left free beside it, and {free} are free"
                )
            }
        }
    }
}
