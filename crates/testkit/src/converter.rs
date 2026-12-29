use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub use sift_convert::Converter;
pub use sift_proto::block::Piece;
pub use sift_proto::readout::{Body, Readout};

use sift_convert::{Allotment, ConvertFault, ConverterKind, TurnEnd, Unfolding, finish};
use sift_core::held::locked;
use sift_core::text::Kind;
use sift_proto::converting::Sent;
use sift_proto::inside::InnerPlace;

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

    fn convert(&self, name: &str, sent: &Sent, unfolding: &mut Unfolding) -> Result<TurnEnd, ConvertFault> {
        let Sent::Path { path, size } = sent else { return self.fake.convert(name, sent, unfolding) };
        locked(&self.located).push(FileCall { name: name.to_owned(), path: PathBuf::from(path), size: *size });
        self.fake.convert(name, &Sent::Bytes(Vec::new()), unfolding)
    }
}

pub const DRAWN_AT_FIRST: u64 = 1;

struct FakeState {
    kinds: BTreeMap<String, ConverterKind>,
    allotment: Allotment,
    trouble: Trouble,
    calls: Vec<String>,
    gate: Option<std::sync::Arc<Latch>>,
    scripted: BTreeMap<String, Vec<Readout>>,
    stops: BTreeMap<String, ConvertFault>,
    turn: Option<usize>,
    tells_last: bool,
    drawing: u64,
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

#[must_use]
pub fn entered(fake: &ConverterFake) -> bool {
    !fake.entered.closed_after(Duration::ZERO)
}

pub fn draw_as(fake: &ConverterFake, version: u64) {
    locked(&fake.kept).drawing = version;
}

pub fn script(fake: &ConverterFake, name: &str, blocks: Vec<Piece>) {
    locked(&fake.kept).scripted.insert(name.to_owned(), Readout::whole(blocks));
}

pub fn lay(fake: &ConverterFake, name: &str, readouts: Vec<Readout>) {
    locked(&fake.kept).scripted.insert(name.to_owned(), readouts);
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

pub fn read_whole(converter: &dyn Converter, name: &str, bytes: Vec<u8>) -> Result<Vec<Readout>, ConvertFault> {
    let mut unfolding = Unfolding::default();
    converter.convert(name, &Sent::Bytes(bytes), &mut unfolding)?;
    Ok(readouts_of(unfolding))
}

pub fn read_file(converter: &dyn Converter, name: &str, file: &Path, size: u64) -> Result<Vec<Readout>, ConvertFault> {
    let mut unfolding = Unfolding::default();
    let sent = Sent::Path { path: file.to_string_lossy().into_owned(), size };
    converter.convert(name, &sent, &mut unfolding)?;
    Ok(readouts_of(unfolding))
}

#[must_use]
pub fn readouts_of(mut unfolding: Unfolding) -> Vec<Readout> {
    let inner = unfolding.inner();
    unfolding.own().into_iter().chain(inner).collect()
}

pub fn turn_after(fake: &ConverterFake, files: usize) {
    locked(&fake.kept).turn = Some(files);
}

pub fn tell_last(fake: &ConverterFake) {
    locked(&fake.kept).tells_last = true;
}

fn gone_through(kept: &FakeState, name: &str, unfolding: &mut Unfolding) -> Option<Result<TurnEnd, ConvertFault>> {
    if let Some(fault) = kept.stops.get(name) {
        return Some(Err(fault.clone()));
    }
    let mut readouts = kept.scripted.get(name)?.iter();
    let whole = InnerPlace::default();
    let own = readouts.next().filter(|_| kept.tells_last || !whole.encloses(&unfolding.terms().after)).cloned();
    if !kept.tells_last {
        return Some(tell(unfolding, own).and_then(|()| read_inside(kept, readouts, unfolding)));
    }
    let end = read_inside(kept, readouts, unfolding);
    Some(if end == Ok(TurnEnd::Read) { tell(unfolding, own).and(end) } else { end })
}

fn tell(unfolding: &mut Unfolding, own: Option<Readout>) -> Result<(), ConvertFault> {
    own.map_or(Ok(()), |told| unfolding.hold(InnerPlace::default(), told))
}

fn read_inside<'a>(
    kept: &FakeState,
    readouts: impl Iterator<Item = &'a Readout>,
    unfolding: &mut Unfolding,
) -> Result<TurnEnd, ConvertFault> {
    let mut left = kept.turn.unwrap_or(usize::MAX);
    for (step, readout) in (1..).zip(readouts) {
        let place = InnerPlace::default().inner(step);
        if place.done_by(&unfolding.terms().after) || is_off(kept, &readout.name, &unfolding.terms().unread) {
            continue;
        }
        unfolding.enters(readout.name.clone(), place.clone());
        if left == 0 && unfolding.pauses() {
            return Ok(TurnEnd::Paused);
        }
        if let Some(fault) = kept.stops.get(&readout.name) {
            return Err(unfolding.stopped(fault.clone()));
        }
        unfolding.hold(place, readout.clone())?;
        unfolding.enters(String::new(), InnerPlace::default());
        left = left.saturating_sub(1);
    }
    finish(unfolding, Vec::new()).map(|()| TurnEnd::Read)
}

fn is_off(kept: &FakeState, name: &str, unread: &[String]) -> bool {
    let holders = name.match_indices('/').filter_map(|(at, _)| name.get(..at));
    holders.chain([name]).filter_map(|path| kind_of(kept, path)).any(|kind| unread.contains(&kind.name))
}

fn kind_of(kept: &FakeState, name: &str) -> Option<ConverterKind> {
    let extension = name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase())?;
    kept.kinds.get(&extension).cloned()
}

fn spoken(sent: &Sent) -> Vec<Readout> {
    let text = match sent {
        Sent::Bytes(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        Sent::Path { path, .. } => path.clone(),
    };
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
            turn: None,
            tells_last: false,
            drawing: DRAWN_AT_FIRST,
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
        kind_of(&locked(&self.kept), name)
    }

    fn drawing(&self) -> u64 {
        locked(&self.kept).drawing
    }

    fn allotment(&self) -> Allotment {
        locked(&self.kept).allotment
    }

    fn convert(&self, name: &str, sent: &Sent, unfolding: &mut Unfolding) -> Result<TurnEnd, ConvertFault> {
        let (trouble, gate, calls) = {
            let mut kept = locked(&self.kept);
            kept.calls.push(name.to_owned());
            (kept.trouble.clone(), kept.gate.clone(), kept.calls.len())
        };
        if let Some(gate) = gate {
            self.entered.release();
            gate.closed_after(HANG);
        }
        let sound = match &trouble {
            Trouble::None => true,
            Trouble::Overtaken(most) => calls > *most,
            Trouble::EndsOnce => self.once.swap(true, Ordering::SeqCst),
            Trouble::Fails(_)
            | Trouble::Hangs
            | Trouble::Dies
            | Trouble::Missing
            | Trouble::Garbage
            | Trouble::Gigabyte => false,
        };
        if !sound {
            return Err(fault_of(trouble, self.allotment().patience));
        }
        let read = gone_through(&locked(&self.kept), name, unfolding);
        read.unwrap_or_else(|| finish(unfolding, spoken(sent)).map(|()| TurnEnd::Read))
    }
}
