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

    fn convert(&self, name: &str, bytes: Vec<u8>) -> Result<Vec<Readout>, ConvertFault> {
        self.fake.convert(name, bytes)
    }

    fn convert_file(&self, name: &str, file: &Path, size: u64) -> Result<Vec<Readout>, ConvertFault> {
        locked(&self.located).push(FileCall { name: name.to_owned(), path: file.to_path_buf(), size });
        self.fake.convert(name, Vec::new())
    }
}

struct FakeState {
    kinds: BTreeMap<String, ConverterKind>,
    allotment: Allotment,
    trouble: Trouble,
    calls: Vec<String>,
    gate: Option<std::sync::Arc<Latch>>,
    scripted: BTreeMap<String, Vec<Readout>>,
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

impl Converter for ConverterFake {
    fn kind(&self, name: &str) -> Option<ConverterKind> {
        let extension = name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase())?;
        locked(&self.kept).kinds.get(&extension).cloned()
    }

    fn allotment(&self) -> Allotment {
        locked(&self.kept).allotment
    }

    fn convert(&self, name: &str, bytes: Vec<u8>) -> Result<Vec<Readout>, ConvertFault> {
        let (trouble, gate) = {
            let mut kept = locked(&self.kept);
            kept.calls.push(name.to_owned());
            (kept.trouble.clone(), kept.gate.clone())
        };
        if let Some(gate) = gate {
            self.entered.release();
            gate.closed_after(HANG);
        }
        match trouble {
            Trouble::None => {
                let scripted = locked(&self.kept).scripted.get(name).cloned();
                Ok(scripted.unwrap_or_else(|| spoken(&bytes)))
            }
            Trouble::Fails(reason) => Err(ConvertFault::Refused(reason)),
            Trouble::Hangs => Err(ConvertFault::Late(self.allotment().patience)),
            Trouble::Missing => Err(ConvertFault::Unreachable("the convert worker could not be reached".to_owned())),
            Trouble::Dies => Err(ConvertFault::Ended(
                "the convert worker ended without an answer: run it by hand to see why".to_owned(),
            )),
            Trouble::Garbage => Err(ConvertFault::Ended(
                "a message arrived damaged: the bytes end early or hold a value out of range".to_owned(),
            )),
            Trouble::Gigabyte => Err(ConvertFault::Ended("a message larger than 256 MiB was announced".to_owned())),
            Trouble::EndsOnce => {
                if self.once.swap(true, Ordering::SeqCst) {
                    Ok(spoken(&bytes))
                } else {
                    Err(ConvertFault::Ended(
                        "the convert worker ended without an answer: run it by hand to see why".to_owned(),
                    ))
                }
            }
        }
    }
}
