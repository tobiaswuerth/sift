use std::fmt;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::time::SECONDS_IN_MINUTE;
use sift_model::libraries::ModelRoute;

use crate::config::{AgentNamed, Config, ModelChoice, NONE};
use crate::reply::SettingChanged;
use crate::tuning::Readable;

const MIB: u64 = 1 << 20;
const MOST_IDLE_MINUTES: u64 = 24 * 60;
const MOST_SECONDS: u64 = 60 * 60;
const LEAST_MEMORY_MIB: u64 = 64;
const MOST_MEMORY_MIB: u64 = 64 << 10;
const MASK: &str = "redacted";
const EVERY_DIMENSION: &str = "all";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stated {
    Text(String),
    Number(u64),
    Switch(bool),
}

impl fmt::Display for Stated {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(text) => formatter.write_str(text),
            Self::Number(number) => write!(formatter, "{number}"),
            Self::Switch(on) => write!(formatter, "{on}"),
        }
    }
}

pub type FolderSlot = fn(&mut Config) -> &mut Option<PathBuf>;

pub enum TextSlot {
    Folder(FolderSlot),
    Package(fn(&mut Config) -> &mut ModelChoice),
    Agent,
    Route,
    Address,
}

pub enum NumberSlot {
    Minutes(fn(&mut Config) -> &mut Duration),
    Seconds(fn(&mut Config) -> &mut Duration),
    Mebibytes(fn(&mut Config) -> &mut u64),
}

impl NumberSlot {
    #[must_use]
    pub const fn range(&self) -> RangeInclusive<u64> {
        match self {
            Self::Minutes(_) => 1..=MOST_IDLE_MINUTES,
            Self::Seconds(_) => 1..=MOST_SECONDS,
            Self::Mebibytes(_) => LEAST_MEMORY_MIB..=MOST_MEMORY_MIB,
        }
    }

    pub fn set(&self, config: &mut Config, count: u64) {
        match self {
            Self::Minutes(slot) => *slot(config) = Duration::from_mins(count),
            Self::Seconds(slot) => *slot(config) = Duration::from_secs(count),
            Self::Mebibytes(slot) => *slot(config) = count.saturating_mul(MIB),
        }
    }
}

pub enum Put {
    Text(TextSlot),
    Number(NumberSlot),
    Reads(Readable),
}

impl Put {
    const fn secret(&self) -> bool {
        matches!(self, Self::Text(TextSlot::Agent))
    }

    const fn absent(&self) -> &'static str {
        if matches!(self, Self::Text(TextSlot::Route)) { ModelRoute::Cpu.word() } else { NONE }
    }
}

pub type Read = fn(&Config) -> Option<Stated>;

pub struct Tunable {
    pub table: &'static str,
    pub key: &'static str,
    pub stated: Read,
    pub put: Put,
}

impl Tunable {
    #[must_use]
    pub fn shown(&self, config: &Config) -> String {
        let Some(stated) = (self.stated)(config) else { return self.put.absent().to_owned() };
        let written = stated.to_string();
        match written.rsplit_once('@') {
            Some((_, address)) if self.put.secret() => format!("{MASK}@{address}"),
            _ => written,
        }
    }
}

fn folder(path: &Path) -> Stated {
    Stated::Text(path.to_string_lossy().into_owned())
}

fn agent(held: &AgentNamed) -> Stated {
    Stated::Text(held.written())
}

const fn minutes(span: Duration) -> Stated {
    Stated::Number(span.as_secs().div_euclid(SECONDS_IN_MINUTE))
}

const fn read(config: &Config, readable: Readable) -> Stated {
    Stated::Switch(!config.tuning.unread.holds(readable))
}

pub const TUNABLES: &[Tunable] = &[
    Tunable {
        table: "model",
        key: "package",
        stated: |config| config.model.written().map(folder),
        put: Put::Text(TextSlot::Package(|config| &mut config.model)),
    },
    Tunable {
        table: "ranker",
        key: "package",
        stated: |config| config.ranker.written().map(folder),
        put: Put::Text(TextSlot::Package(|config| &mut config.ranker)),
    },
    Tunable {
        table: "reader",
        key: "package",
        stated: |config| config.reader.written().map(folder),
        put: Put::Text(TextSlot::Package(|config| &mut config.reader)),
    },
    Tunable {
        table: "agent",
        key: "address",
        stated: |config| config.agent.as_ref().map(agent),
        put: Put::Text(TextSlot::Agent),
    },
    Tunable {
        table: "agent",
        key: "certificate",
        stated: |config| config.agent_certificate.as_deref().map(folder),
        put: Put::Text(TextSlot::Folder(|config| &mut config.agent_certificate)),
    },
    Tunable {
        table: "agent",
        key: "packages",
        stated: |config| config.agent_packages.as_deref().map(folder),
        put: Put::Text(TextSlot::Folder(|config| &mut config.agent_packages)),
    },
    Tunable {
        table: "runtime",
        key: "library",
        stated: |config| config.runtime.as_deref().map(folder),
        put: Put::Text(TextSlot::Folder(|config| &mut config.runtime)),
    },
    Tunable {
        table: "runtime",
        key: "device",
        stated: |config| config.route.map(|route| Stated::Text(route.word().to_owned())),
        put: Put::Text(TextSlot::Route),
    },
    Tunable {
        table: "door",
        key: "listen",
        stated: |config| config.listen.clone().map(Stated::Text),
        put: Put::Text(TextSlot::Address),
    },
    Tunable {
        table: "door",
        key: "certificate",
        stated: |config| config.certificate.as_deref().map(folder),
        put: Put::Text(TextSlot::Folder(|config| &mut config.certificate)),
    },
    Tunable {
        table: "door",
        key: "key",
        stated: |config| config.key.as_deref().map(folder),
        put: Put::Text(TextSlot::Folder(|config| &mut config.key)),
    },
    Tunable {
        table: "door",
        key: "answer_seconds",
        stated: |config| Some(Stated::Number(config.tuning.door_answer.as_secs())),
        put: Put::Number(NumberSlot::Seconds(|config| &mut config.tuning.door_answer)),
    },
    Tunable {
        table: "engine",
        key: "idle_minutes",
        stated: |config| Some(minutes(config.tuning.engine_idle)),
        put: Put::Number(NumberSlot::Minutes(|config| &mut config.tuning.engine_idle)),
    },
    Tunable {
        table: "reading",
        key: "pdf",
        stated: |config| Some(read(config, Readable::Pdf)),
        put: Put::Reads(Readable::Pdf),
    },
    Tunable {
        table: "reading",
        key: "word",
        stated: |config| Some(read(config, Readable::Word)),
        put: Put::Reads(Readable::Word),
    },
    Tunable {
        table: "reading",
        key: "powerpoint",
        stated: |config| Some(read(config, Readable::Powerpoint)),
        put: Put::Reads(Readable::Powerpoint),
    },
    Tunable {
        table: "reading",
        key: "excel",
        stated: |config| Some(read(config, Readable::Excel)),
        put: Put::Reads(Readable::Excel),
    },
    Tunable {
        table: "reading",
        key: "web",
        stated: |config| Some(read(config, Readable::Web)),
        put: Put::Reads(Readable::Web),
    },
    Tunable {
        table: "reading",
        key: "mail",
        stated: |config| Some(read(config, Readable::Mail)),
        put: Put::Reads(Readable::Mail),
    },
    Tunable {
        table: "reading",
        key: "archives",
        stated: |config| Some(read(config, Readable::Archives)),
        put: Put::Reads(Readable::Archives),
    },
    Tunable {
        table: "reading",
        key: "seconds_a_file",
        stated: |config| Some(Stated::Number(config.tuning.file_patience.as_secs())),
        put: Put::Number(NumberSlot::Seconds(|config| &mut config.tuning.file_patience)),
    },
    Tunable {
        table: "reading",
        key: "memory_mib",
        stated: |config| Some(Stated::Number(config.tuning.convert_memory.div_euclid(MIB))),
        put: Put::Number(NumberSlot::Mebibytes(|config| &mut config.tuning.convert_memory)),
    },
];

#[must_use]
pub fn changed(config: &Config) -> Vec<SettingChanged> {
    let plain = Config::default();
    let tuned = TUNABLES.iter().filter_map(|tunable| {
        let key = format!("{}.{}", tunable.table, tunable.key);
        let (value, default) = (tunable.shown(config), tunable.shown(&plain));
        (value != default).then_some(SettingChanged { key, value, default })
    });
    let kept = config.dimensions.iter().map(|(name, kept)| SettingChanged {
        key: format!("collections.{name}.dimensions"),
        value: kept.to_string(),
        default: EVERY_DIMENSION.to_owned(),
    });
    tuned.chain(kept).collect()
}
