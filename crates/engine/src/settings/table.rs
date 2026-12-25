use std::fmt;
use std::num::NonZeroU32;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::num::{far, thin};
use sift_core::time::SECONDS_IN_MINUTE;
use sift_model::libraries::ModelRoute;

use crate::config::{Config, ModelChoice, NONE, Origin, WorkerAt};
use crate::tuning::Readable;

const MIB: u64 = 1 << 20;
const MOST_IDLE_MINUTES: u64 = 24 * 60;
const MOST_FILE_SECONDS: u64 = 60 * 60;
const LEAST_MEMORY_MIB: u64 = 64;
const MOST_MEMORY_MIB: u64 = 64 << 10;
const MOST_WORKER_THREADS: u64 = 1 << 10;
const MASK: &str = "redacted";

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
pub type WorkerSlot = fn(&mut Config) -> &mut Option<WorkerAt>;

pub enum TextSlot {
    Folder(FolderSlot),
    Package(fn(&mut Config) -> &mut ModelChoice),
    Worker(WorkerSlot),
    Route,
    Address,
}

pub enum NumberSlot {
    Minutes(fn(&mut Config) -> &mut Duration),
    Seconds(fn(&mut Config) -> &mut Duration),
    Mebibytes(fn(&mut Config) -> &mut u64),
    Threads(fn(&mut Config) -> &mut Option<NonZeroU32>),
}

impl NumberSlot {
    #[must_use]
    pub const fn range(&self) -> RangeInclusive<u64> {
        match self {
            Self::Minutes(_) => 1..=MOST_IDLE_MINUTES,
            Self::Seconds(_) => 1..=MOST_FILE_SECONDS,
            Self::Mebibytes(_) => LEAST_MEMORY_MIB..=MOST_MEMORY_MIB,
            Self::Threads(_) => 1..=MOST_WORKER_THREADS,
        }
    }

    pub fn set(&self, config: &mut Config, count: u64) {
        match self {
            Self::Minutes(slot) => *slot(config) = Duration::from_mins(count),
            Self::Seconds(slot) => *slot(config) = Duration::from_secs(count),
            Self::Mebibytes(slot) => *slot(config) = count.saturating_mul(MIB),
            Self::Threads(slot) => *slot(config) = NonZeroU32::new(thin(far(count))),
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
        matches!(self, Self::Text(TextSlot::Worker(_)))
    }

    const fn absent(&self) -> &'static str {
        if matches!(self, Self::Text(TextSlot::Route)) { ModelRoute::Cpu.word() } else { NONE }
    }
}

pub type Read = fn(&Config) -> Option<Stated>;

pub struct Tunable {
    pub table: &'static str,
    pub key: &'static str,
    pub about: &'static str,
    pub stated: Read,
    pub put: Put,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InForce {
    pub key: String,
    pub value: String,
    pub default: bool,
    pub about: &'static str,
}

fn folder(path: &Path) -> Stated {
    Stated::Text(path.to_string_lossy().into_owned())
}

fn worker(held: &WorkerAt) -> Stated {
    Stated::Text(held.written())
}

const fn minutes(span: Duration) -> Stated {
    Stated::Number(span.as_secs().div_euclid(SECONDS_IN_MINUTE))
}

const fn read(config: &Config, readable: Readable) -> Stated {
    Stated::Switch(!config.tuning.unread.holds(readable))
}

const EMBEDS: &str = "Another machine's sift-model that runs the embedding model, as token@host:port";
const RANKS: &str = "Another machine's sift-model that runs the ranking model, as token@host:port";
const READS: &str = "Another machine's sift-model that runs the reading model, as token@host:port";
const VOUCHES: &str = "The certificate that vouches for that worker, a PEM file, in place of this machine's store";

pub const TUNABLES: &[Tunable] = &[
    Tunable {
        table: "model",
        key: "package",
        about: "The embedding model's package folder, or none; without it sift searches by words only",
        stated: |config| config.model.written().map(folder),
        put: Put::Text(TextSlot::Package(|config| &mut config.model)),
    },
    Tunable {
        table: "model",
        key: "worker",
        about: EMBEDS,
        stated: |config| config.worker.as_ref().map(worker),
        put: Put::Text(TextSlot::Worker(|config| &mut config.worker)),
    },
    Tunable {
        table: "model",
        key: "worker_certificate",
        about: VOUCHES,
        stated: |config| config.worker_certificate.as_deref().map(folder),
        put: Put::Text(TextSlot::Folder(|config| &mut config.worker_certificate)),
    },
    Tunable {
        table: "model",
        key: "idle_minutes",
        about: "Minutes without a call after which a loaded model leaves memory",
        stated: |config| Some(minutes(config.tuning.model_idle)),
        put: Put::Number(NumberSlot::Minutes(|config| &mut config.tuning.model_idle)),
    },
    Tunable {
        table: "ranker",
        key: "package",
        about: "The ranking model's package folder, or none; without it no model ranks what was found",
        stated: |config| config.ranker.written().map(folder),
        put: Put::Text(TextSlot::Package(|config| &mut config.ranker)),
    },
    Tunable {
        table: "ranker",
        key: "worker",
        about: RANKS,
        stated: |config| config.ranker_worker.as_ref().map(worker),
        put: Put::Text(TextSlot::Worker(|config| &mut config.ranker_worker)),
    },
    Tunable {
        table: "ranker",
        key: "worker_certificate",
        about: VOUCHES,
        stated: |config| config.ranker_certificate.as_deref().map(folder),
        put: Put::Text(TextSlot::Folder(|config| &mut config.ranker_certificate)),
    },
    Tunable {
        table: "reader",
        key: "package",
        about: "The folder that holds the reading model's packages side by side, or none; without it pages without text wait",
        stated: |config| config.reader.written().map(folder),
        put: Put::Text(TextSlot::Package(|config| &mut config.reader)),
    },
    Tunable {
        table: "reader",
        key: "worker",
        about: READS,
        stated: |config| config.reader_worker.as_ref().map(worker),
        put: Put::Text(TextSlot::Worker(|config| &mut config.reader_worker)),
    },
    Tunable {
        table: "reader",
        key: "worker_certificate",
        about: VOUCHES,
        stated: |config| config.reader_certificate.as_deref().map(folder),
        put: Put::Text(TextSlot::Folder(|config| &mut config.reader_certificate)),
    },
    Tunable {
        table: "runtime",
        key: "library",
        about: "The folder that holds ONNX Runtime, in place of the one `sift setup` brings",
        stated: |config| config.runtime.as_deref().map(folder),
        put: Put::Text(TextSlot::Folder(|config| &mut config.runtime)),
    },
    Tunable {
        table: "runtime",
        key: "device",
        about: "The route the models run on: tensorrt or rtx on an NVIDIA GPU, or cpu; `sift setup` sets it",
        stated: |config| config.route.map(|route| Stated::Text(route.word().to_owned())),
        put: Put::Text(TextSlot::Route),
    },
    Tunable {
        table: "runtime",
        key: "threads",
        about: "The most threads each model takes on the processor, also for the pictures it prepares there for a GPU; none gives it one for each core",
        stated: |config| config.threads.map(|threads| Stated::Number(u64::from(threads.get()))),
        put: Put::Number(NumberSlot::Threads(|config| &mut config.threads)),
    },
    Tunable {
        table: "door",
        key: "listen",
        about: "The network door's address, as host:port; without it only this machine calls",
        stated: |config| config.listen.clone().map(Stated::Text),
        put: Put::Text(TextSlot::Address),
    },
    Tunable {
        table: "door",
        key: "certificate",
        about: "The certificate the network door shows, a PEM file with its chain; a door other machines reach needs one",
        stated: |config| config.certificate.as_deref().map(folder),
        put: Put::Text(TextSlot::Folder(|config| &mut config.certificate)),
    },
    Tunable {
        table: "door",
        key: "key",
        about: "The private key of the door's certificate, a PEM file",
        stated: |config| config.key.as_deref().map(folder),
        put: Put::Text(TextSlot::Folder(|config| &mut config.key)),
    },
    Tunable {
        table: "engine",
        key: "idle_minutes",
        about: "Minutes without a call after which an engine that a command started ends",
        stated: |config| Some(minutes(config.tuning.engine_idle)),
        put: Put::Number(NumberSlot::Minutes(|config| &mut config.tuning.engine_idle)),
    },
    Tunable {
        table: "reading",
        key: "pdf",
        about: "Whether PDF files are read",
        stated: |config| Some(read(config, Readable::Pdf)),
        put: Put::Reads(Readable::Pdf),
    },
    Tunable {
        table: "reading",
        key: "word",
        about: "Whether Word files, rich text and OpenDocument texts are read",
        stated: |config| Some(read(config, Readable::Word)),
        put: Put::Reads(Readable::Word),
    },
    Tunable {
        table: "reading",
        key: "powerpoint",
        about: "Whether PowerPoint files and OpenDocument presentations are read",
        stated: |config| Some(read(config, Readable::Powerpoint)),
        put: Put::Reads(Readable::Powerpoint),
    },
    Tunable {
        table: "reading",
        key: "excel",
        about: "Whether Excel files and OpenDocument spreadsheets are read",
        stated: |config| Some(read(config, Readable::Excel)),
        put: Put::Reads(Readable::Excel),
    },
    Tunable {
        table: "reading",
        key: "web",
        about: "Whether web pages saved as files are read",
        stated: |config| Some(read(config, Readable::Web)),
        put: Put::Reads(Readable::Web),
    },
    Tunable {
        table: "reading",
        key: "mail",
        about: "Whether mail files are read, each attachment a document of its own",
        stated: |config| Some(read(config, Readable::Mail)),
        put: Put::Reads(Readable::Mail),
    },
    Tunable {
        table: "reading",
        key: "archives",
        about: "Whether archives are read, each file inside a document of its own",
        stated: |config| Some(read(config, Readable::Archives)),
        put: Put::Reads(Readable::Archives),
    },
    Tunable {
        table: "reading",
        key: "seconds_a_file",
        about: "Seconds the convert worker may take to read one file",
        stated: |config| Some(Stated::Number(config.tuning.file_patience.as_secs())),
        put: Put::Number(NumberSlot::Seconds(|config| &mut config.tuning.file_patience)),
    },
    Tunable {
        table: "reading",
        key: "memory_mib",
        about: "Mebibytes of memory the convert worker may use",
        stated: |config| Some(Stated::Number(config.tuning.convert_memory.div_euclid(MIB))),
        put: Put::Number(NumberSlot::Mebibytes(|config| &mut config.tuning.convert_memory)),
    },
];

fn masked(tunable: &Tunable, stated: &Stated) -> String {
    let written = stated.to_string();
    match written.rsplit_once('@') {
        Some((_, address)) if tunable.put.secret() => format!("{MASK}@{address}"),
        _ => written,
    }
}

fn collection(name: &str, origin: &Origin) -> InForce {
    let value = match origin {
        Origin::Folder(folder) => folder.to_string_lossy().into_owned(),
        Origin::Remote(remote) => format!("{}/{}", remote.address, remote.collection),
    };
    InForce { key: format!("collections.{name}"), value, default: false, about: "A collection and its source" }
}

#[must_use]
pub fn listed(config: &Config) -> Vec<InForce> {
    let plain = Config::default();
    let tuned = TUNABLES.iter().map(|tunable| {
        let stated = (tunable.stated)(config);
        InForce {
            key: format!("{}.{}", tunable.table, tunable.key),
            value: stated.as_ref().map_or_else(|| tunable.put.absent().to_owned(), |stated| masked(tunable, stated)),
            default: stated == (tunable.stated)(&plain),
            about: tunable.about,
        }
    });
    let kept = config.dimensions.iter().map(|(name, kept)| InForce {
        key: format!("collections.{name}.dimensions"),
        value: kept.to_string(),
        default: false,
        about: "How many dimensions of each vector the collection keeps",
    });
    tuned.chain(config.collections.iter().map(|(name, origin)| collection(name, origin))).chain(kept).collect()
}
