use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub use sift_convert::Converter;
pub use sift_proto::block::Piece;
pub use sift_proto::readout::{Body, Readout};

use sift_convert::{Allotment, ConvertFault, ConverterKind};
use sift_core::held::locked;
use sift_core::text::Kind;
use sift_proto::message::SkippedFile;

use crate::latch::Latch;

const HANG: Duration = Duration::from_secs(30);
const MEMORY: u64 = 512 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    None,
    Fails(String),
    Hangs,
    Dies,
    Missing,
    Garbage,
    Gigabyte,
    EndsOnce,
    Overtaken(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileCall {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
}

pub struct FilingConverter {
    fake: Arc<ConverterFake>,
    located: Mutex<Vec<FileCall>>,
}

impl FilingConverter {
    #[must_use]
    pub const fn new(fake: Arc<ConverterFake>) -> Self {
        Self { fake, located: Mutex::new(Vec::new()) }
    }

    #[must_use]
    pub fn located(&self) -> Vec<FileCall> {
        locked(&self.located).clone()
    }
}

impl Converter for FilingConverter {
    fn kind(&self, name: &str) -> Option<ConverterKind> {
        self.fake.kind(name)
    }

    fn allotment(&self) -> Allotment {
        self.fake.allotment()
    }

    fn convert(&self, name: &str, bytes: Vec<u8>, skipped: &[SkippedFile]) -> Result<Vec<Readout>, ConvertFault> {
        self.fake.convert(name, bytes, skipped)
    }

    fn convert_file(
        &self,
        name: &str,
        file: &Path,
        size: u64,
        skipped: &[SkippedFile],
    ) -> Result<Vec<Readout>, ConvertFault> {
        locked(&self.located).push(FileCall { name: name.to_owned(), path: file.to_path_buf(), size });
        self.fake.convert(name, Vec::new(), skipped)
    }
}

struct FakeState {
    kinds: BTreeMap<String, ConverterKind>,
    allotment: Allotment,
    trouble: Trouble,
    calls: Vec<String>,
    gate: Option<std::sync::Arc<Latch>>,
    scripted: BTreeMap<String, Vec<Readout>>,
    stops: BTreeMap<String, ConvertFault>,
}

pub struct ConverterFake {
    kept: Mutex<FakeState>,
    once: AtomicBool,
    entered: Latch,
}

impl Default for ConverterFake {
    fn default() -> Self {
        Self::new()
    }
}

pub fn allot(fake: &ConverterFake, allotment: Allotment) {
    locked(&fake.kept).allotment = allotment;
}

pub fn change(fake: &ConverterFake, extension: &str, version: u64) {
    if let Some(kind) = locked(&fake.kept).kinds.get_mut(extension) {
        kind.version = version;
    }
}

pub fn script(fake: &ConverterFake, name: &str, blocks: Vec<Piece>) {
    locked(&fake.kept).scripted.insert(name.to_owned(), Readout::whole(blocks));
}

pub fn nest(fake: &ConverterFake, name: &str, readouts: Vec<Readout>) {
    let mut kept = locked(&fake.kept);
    let extension = name.rsplit_once('.').map_or(name, |(_, extension)| extension).to_ascii_lowercase();
    if let Some(kind) = kept.kinds.get_mut(&extension) {
        kind.nests = true;
    }
    kept.scripted.insert(name.to_owned(), readouts);
}

pub fn stop_on(fake: &ConverterFake, path: &str, fault: ConvertFault) {
    locked(&fake.kept).stops.insert(path.to_owned(), fault);
}

pub fn pass(fake: &ConverterFake, path: &str) {
    locked(&fake.kept).stops.remove(path);
}

fn gone_through(kept: &FakeState, name: &str, skipped: &[SkippedFile]) -> Option<Result<Vec<Readout>, ConvertFault>> {
    let read = |readout: &Readout| {
        if let Some(file) = skipped.iter().find(|file| file.path == readout.name) {
            return Ok(Readout { fields: Vec::new(), body: Body::Refused(file.reason.clone()), ..readout.clone() });
        }
        kept.stops.get(&readout.name).map_or_else(
            || Ok(readout.clone()),
            |fault| {
                let (path, fault) = (readout.name.clone(), Box::new(fault.clone()));
                Err(ConvertFault::Inside { path, others: skipped.len(), fault })
            },
        )
    };
    kept.scripted.get(name).map(|readouts| readouts.iter().map(read).collect())
}

fn spoken(bytes: &[u8]) -> Vec<Readout> {
    let text = String::from_utf8_lossy(bytes).into_owned();
    Readout::whole(vec![Piece { kind: Kind::Paragraph, text, place: None, marked: false }])
}

impl ConverterFake {
    #[must_use]
    pub fn new() -> Self {
        let kept = FakeState {
            kinds: BTreeMap::new(),
            allotment: Allotment { memory: MEMORY, patience: HANG },
            trouble: Trouble::None,
            calls: Vec::new(),
            gate: None,
            scripted: BTreeMap::new(),
            stops: BTreeMap::new(),
        };
        Self { kept: Mutex::new(kept), once: AtomicBool::new(false), entered: Latch::default() }
    }

    pub fn supporting(&self, extension: &str, name: &str, version: u64) {
        let mut kept = locked(&self.kept);
        kept.kinds.insert(extension.to_owned(), ConverterKind { name: name.to_owned(), version, nests: false });
    }

    pub fn behaving(&self, trouble: Trouble) {
        locked(&self.kept).trouble = trouble;
    }

    pub fn hold(&self) {
        locked(&self.kept).gate = Some(std::sync::Arc::new(Latch::default()));
    }

    pub fn release(&self) {
        let gate = locked(&self.kept).gate.take();
        if let Some(gate) = gate {
            gate.release();
        }
    }

    #[must_use]
    pub fn calls(&self) -> Vec<String> {
        locked(&self.kept).calls.clone()
    }

    #[must_use]
    pub fn entered(&self) -> bool {
        !self.entered.closed_after(Duration::ZERO)
    }
}

fn fault_of(trouble: Trouble, patience: Duration) -> ConvertFault {
    let told = match trouble {
        Trouble::Overtaken(_) => return ConvertFault::Untaken("the convert worker ended on another file".to_owned()),
        Trouble::Fails(reason) => return ConvertFault::Refused(reason),
        Trouble::Missing => return ConvertFault::Unreachable("the convert worker could not be reached".to_owned()),
        Trouble::Hangs => return ConvertFault::Late(patience),
        Trouble::Garbage => "a message arrived damaged: the bytes end early or hold a value out of range",
        Trouble::Gigabyte => "a message larger than 256 MiB was announced",
        Trouble::None | Trouble::Dies | Trouble::EndsOnce => {
            "the convert worker ended without an answer: run it by hand to see why"
        }
    };
    ConvertFault::Ended(told.to_owned())
}

impl Converter for ConverterFake {
    fn kind(&self, name: &str) -> Option<ConverterKind> {
        let extension = name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase())?;
        locked(&self.kept).kinds.get(&extension).cloned()
    }

    fn allotment(&self) -> Allotment {
        locked(&self.kept).allotment
    }

    fn convert(&self, name: &str, bytes: Vec<u8>, skipped: &[SkippedFile]) -> Result<Vec<Readout>, ConvertFault> {
        let (trouble, gate, calls) = {
            let mut kept = locked(&self.kept);
            kept.calls.push(name.to_owned());
            (kept.trouble.clone(), kept.gate.clone(), kept.calls.len())
        };
        if let Some(gate) = gate {
            self.entered.release();
            gate.closed_after(HANG);
        }
        let spoken = || Ok(spoken(&bytes));
        let healed = match &trouble {
            Trouble::Overtaken(most) => calls > *most,
            Trouble::EndsOnce => self.once.swap(true, Ordering::SeqCst),
            Trouble::None
            | Trouble::Fails(_)
            | Trouble::Hangs
            | Trouble::Dies
            | Trouble::Missing
            | Trouble::Garbage
            | Trouble::Gigabyte => false,
        };
        if healed {
            return spoken();
        }
        if trouble == Trouble::None {
            return gone_through(&locked(&self.kept), name, skipped).unwrap_or_else(spoken);
        }
        Err(fault_of(trouble, self.allotment().patience))
    }
}
