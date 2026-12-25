use std::borrow::Cow;
use std::path::Path;

use ort::memory::{AllocationDevice, AllocatorType, MemoryInfo, MemoryType};
use ort::session::{Session as Inner, SessionInputValue};
use ort::value::{DynValue, Tensor, TensorRef};

use sift_model::formula::TOKEN_INPUT;

use crate::patches::{PLACE_AXES, PatchBatch, TAPS_EACH};
use crate::prompting::{PLACE_NUMBERS, PromptBatch};
use crate::session::{Breakdown, CPU_PLAN, Runtime, TENSORRT_PLAN, fault, listed, planned};

pub(crate) const FEATURES_INPUT: &str = "features";
pub(crate) const PICTURED_INPUT: &str = "pictured";
pub(crate) const POSITIONS_INPUT: &str = "positions";
pub(crate) const REAL_INPUT: &str = "real";
pub(crate) const AT_INPUT: &str = "at";
pub(crate) const CHOSEN_OUTPUT: &str = "chosen";
pub(crate) const SURE_OUTPUT: &str = "sure";
pub(crate) const ROWS_WANTED: &str = "rows_wanted";
pub(crate) const ROOM_WANTED: &str = "room_wanted";
pub(crate) const PATCHES_INPUT: &str = "patches";
pub(crate) const TAPS_INPUT: &str = "taps";
pub(crate) const SHARES_INPUT: &str = "shares";
pub(crate) const PLACES_INPUT: &str = "places";
const CACHE_PARTS: [&str; 2] = ["k", "v"];
const ANSWERS: [&str; 2] = [CHOSEN_OUTPUT, SURE_OUTPUT];

pub(crate) fn cache_name(block: &str, part: &str, number: usize) -> String {
    format!("{block}{part}{number}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReaderRoute {
    Processor,
    Engine,
}

pub struct ReaderFiles<'a> {
    pub decoder: &'a Path,
    pub prompter: Option<&'a Path>,
    pub join: &'a Path,
    pub stack: &'a Path,
    pub blank: &'a Path,
    pub sight: &'a Path,
    pub route: ReaderRoute,
}

pub struct TokensFed<'a> {
    pub tokens: usize,
    pub ids: &'a [i64],
    pub features: &'a [f32],
    pub pictured: &'a [i64],
    pub positions: &'a [i64],
    pub real: &'a [i64],
}

impl<'a> TokensFed<'a> {
    #[must_use]
    pub fn of(batch: &'a PromptBatch) -> Self {
        Self {
            tokens: batch.tokens,
            ids: &batch.ids,
            features: &batch.features,
            pictured: &batch.pictured,
            positions: &batch.positions,
            real: &batch.real,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WordsChosen {
    pub ids: Vec<i64>,
    pub sure: Vec<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodingSizes {
    pub layers: usize,
    pub room: usize,
    pub prompt_rows: usize,
}

pub struct Decoding {
    decoder: Inner,
    prompter: Option<Inner>,
    join: Inner,
    stack: Inner,
    blank: Inner,
    sizes: DecodingSizes,
    old: Vec<DynValue>,
    recent: Vec<DynValue>,
    real: Vec<Vec<i64>>,
    at: usize,
    place: MemoryInfo<'static>,
    processor: MemoryInfo<'static>,
}

#[derive(Clone, Copy)]
struct RowSpan {
    first: usize,
    count: usize,
}

struct BlankCaches {
    old: Vec<DynValue>,
    recent: Vec<DynValue>,
}

struct HeldCaches<'a> {
    old: &'a [DynValue],
    recent: &'a [DynValue],
    layers: usize,
}

struct CallMade {
    chosen: WordsChosen,
    caches: Vec<DynValue>,
}

struct CachePair<'a> {
    first: &'a [DynValue],
    second: &'a [DynValue],
    block: &'a str,
    layers: usize,
}

#[derive(Default)]
pub(super) struct GivenValues<'v> {
    names: Vec<Cow<'static, str>>,
    values: Vec<SessionInputValue<'v>>,
}

impl<'v> GivenValues<'v> {
    pub(super) fn give(&mut self, name: &'static str, value: impl Into<SessionInputValue<'v>>) {
        self.names.push(Cow::Borrowed(name));
        self.values.push(value.into());
    }

    fn lend(&mut self, wanted: Vec<String>, held: &'v [DynValue]) {
        self.names.extend(wanted.into_iter().map(Cow::Owned));
        self.values.extend(held.iter().map(SessionInputValue::from));
    }

    pub(super) fn run(self, session: &mut Inner) -> Result<ort::session::SessionOutputs<'_>, Breakdown> {
        let paired: Vec<_> = self.names.into_iter().zip(self.values).collect();
        session.run(paired).map_err(fault)
    }

    fn run_bound(self, session: &mut Inner, wanted: &WantedOutputs<'_>) -> Result<Vec<DynValue>, Breakdown> {
        let mut binding = session.create_binding().map_err(fault)?;
        for (name, value) in self.names.iter().zip(&self.values) {
            binding.bind_input(name.as_ref(), value).map_err(fault)?;
        }
        let read = wanted.read.iter().map(|name| ((*name).to_owned(), wanted.processor));
        let kept = wanted.kept.iter().map(|name| (name.clone(), wanted.place));
        let bound: Vec<_> = read.chain(kept).collect();
        for (name, memory) in &bound {
            binding.bind_output_to_device(name.as_str(), memory).map_err(fault)?;
        }
        let mut outputs = session.run_binding(&binding).map_err(fault)?;
        bound.iter().map(|(name, _)| one(&mut outputs, name)).collect()
    }
}

struct WantedOutputs<'a> {
    read: &'a [&'a str],
    kept: &'a [String],
    processor: &'a MemoryInfo<'static>,
    place: &'a MemoryInfo<'static>,
}

pub(super) fn opened(runtime: &Runtime, graph: &Path, route: ReaderRoute) -> Result<Inner, Breakdown> {
    let plan = match route {
        ReaderRoute::Processor => CPU_PLAN,
        ReaderRoute::Engine => TENSORRT_PLAN,
    };
    let mut builder = planned(runtime, plan)?.with_execution_providers(listed(plan)).map_err(fault)?;
    builder.commit_from_file(graph).map_err(fault)
}

fn memory(route: ReaderRoute) -> Result<MemoryInfo<'static>, Breakdown> {
    let device = match route {
        ReaderRoute::Processor => AllocationDevice::CPU,
        ReaderRoute::Engine => AllocationDevice::CUDA,
    };
    MemoryInfo::new(device, 0, AllocatorType::Device, MemoryType::Default).map_err(fault)
}

fn names(block: &str, ending: &str, layers: usize) -> Vec<String> {
    let pair = |number: usize| CACHE_PARTS.map(|part| format!("{}{ending}", cache_name(block, part, number)));
    (0..layers).flat_map(pair).collect()
}

pub(super) fn one(outputs: &mut ort::session::SessionOutputs<'_>, name: &str) -> Result<DynValue, Breakdown> {
    outputs.remove(name).ok_or_else(|| Breakdown::Shape(format!("no output {name}")))
}

fn taken(outputs: &mut ort::session::SessionOutputs<'_>, wanted: &[String]) -> Result<Vec<DynValue>, Breakdown> {
    wanted.iter().map(|name| one(outputs, name)).collect()
}

fn fed_rows<'v>(
    fed: &TokensFed<'_>,
    span: RowSpan,
    before: &[Vec<i64>],
    at: usize,
) -> Result<GivenValues<'v>, Breakdown> {
    let tokens = fed.tokens.max(1);
    let width = fed.features.len().checked_div(fed.ids.len()).unwrap_or(0);
    let picked = |flat: &[i64], each: usize| -> Vec<i64> {
        flat.chunks(each.max(1)).skip(span.first).take(span.count).flatten().copied().collect()
    };
    let wide = tokens.saturating_mul(width).max(1);
    let features: Vec<f32> = fed.features.chunks(wide).skip(span.first).take(span.count).flatten().copied().collect();
    let plane = fed.positions.len().checked_div(PLACE_NUMBERS).unwrap_or(0).max(1);
    let positions: Vec<i64> = fed.positions.chunks(plane).flat_map(|numbers| picked(numbers, tokens)).collect();
    let fresh = fed.real.chunks(tokens).skip(span.first).take(span.count);
    let real: Vec<i64> = before.iter().zip(fresh).flat_map(|(held, new)| held.iter().chain(new).copied()).collect();
    let held = real.len().checked_div(span.count).unwrap_or(0);
    let grid = [span.count, fed.tokens];
    let mut given = GivenValues::default();
    given.give(TOKEN_INPUT, Tensor::from_array((grid, picked(fed.ids, tokens))).map_err(fault)?);
    given.give(FEATURES_INPUT, Tensor::from_array(([span.count, fed.tokens, width], features)).map_err(fault)?);
    given.give(PICTURED_INPUT, Tensor::from_array((grid, picked(fed.pictured, tokens))).map_err(fault)?);
    let placed = Tensor::from_array(([PLACE_NUMBERS, span.count, fed.tokens], positions)).map_err(fault)?;
    given.give(POSITIONS_INPUT, placed);
    given.give(REAL_INPUT, Tensor::from_array(([span.count, held], real)).map_err(fault)?);
    given.give(AT_INPUT, Tensor::from_array(([1_usize], vec![i64::try_from(at).unwrap_or(0)])).map_err(fault)?);
    Ok(given)
}

fn decoded<'v>(
    session: &mut Inner,
    mut given: GivenValues<'v>,
    held: &HeldCaches<'v>,
    wanted: &WantedOutputs<'_>,
) -> Result<CallMade, Breakdown> {
    given.lend(names("o", "", held.layers), held.old);
    given.lend(names("r", "", held.layers), held.recent);
    let mut answered = given.run_bound(session, wanted)?.into_iter();
    let chosen = read_chosen(answered.next(), answered.next())?;
    Ok(CallMade { chosen, caches: answered.collect() })
}

fn paired(
    session: &mut Inner,
    pair: &CachePair<'_>,
    places: [&MemoryInfo<'static>; 2],
) -> Result<Vec<DynValue>, Breakdown> {
    let [processor, place] = places;
    let mut given = GivenValues::default();
    given.lend(names("o", "", pair.layers), pair.first);
    given.lend(names(pair.block, "", pair.layers), pair.second);
    let kept = names("o", "_out", pair.layers);
    given.run_bound(session, &WantedOutputs { read: &[], kept: &kept, processor, place })
}

impl Decoding {
    pub fn open(runtime: &Runtime, files: &ReaderFiles<'_>, sizes: DecodingSizes) -> Result<Self, Breakdown> {
        let route = files.route;
        let (place, processor) = (memory(route)?, memory(ReaderRoute::Processor)?);
        let decoder = opened(runtime, files.decoder, route)?;
        let prompter = files.prompter.map(|graph| opened(runtime, graph, route)).transpose()?;
        let (join, stack) = (opened(runtime, files.join, route)?, opened(runtime, files.stack, route)?);
        let blank = opened(runtime, files.blank, ReaderRoute::Processor)?;
        let (old, recent, real) = (Vec::new(), Vec::new(), Vec::new());
        Ok(Self { decoder, prompter, join, stack, blank, sizes, old, recent, real, at: 0, place, processor })
    }

    pub fn prompt(&mut self, fed: &TokensFed<'_>) -> Result<WordsChosen, Breakdown> {
        let rows = fed.ids.len().checked_div(fed.tokens).unwrap_or(0);
        let each = self.sizes.prompt_rows.clamp(1, rows.max(1));
        let mut chosen = WordsChosen { ids: Vec::with_capacity(rows), sure: Vec::with_capacity(rows) };
        let mut gathered: Vec<DynValue> = Vec::new();
        for first in (0..rows).step_by(each) {
            let span = RowSpan { first, count: each.min(rows.saturating_sub(first)) };
            let made = self.prompt_part(fed, span)?;
            chosen.ids.extend(made.chosen.ids);
            chosen.sure.extend(made.chosen.sure);
            gathered = if gathered.is_empty() { made.caches } else { self.stacked(&gathered, &made.caches)? };
        }
        self.old = gathered;
        self.recent = self.blanked(rows)?.recent;
        self.real = fed.real.chunks(fed.tokens.max(1)).map(<[i64]>::to_vec).collect();
        self.at = 0;
        Ok(chosen)
    }

    pub fn step(&mut self, fed: &TokensFed<'_>) -> Result<WordsChosen, Breakdown> {
        if self.at == self.sizes.room {
            self.fold_recent()?;
        }
        let given = fed_rows(fed, RowSpan { first: 0, count: self.real.len() }, &self.real, self.at)?;
        let blocks = names("r", "_out", self.sizes.layers);
        let wanted = WantedOutputs { read: &ANSWERS, kept: &blocks, processor: &self.processor, place: &self.place };
        let held = HeldCaches { old: &self.old, recent: &self.recent, layers: self.sizes.layers };
        let made = decoded(&mut self.decoder, given, &held, &wanted)?;
        self.recent = made.caches;
        self.at = self.at.saturating_add(1);
        Ok(made.chosen)
    }

    fn prompt_part(&mut self, fed: &TokensFed<'_>, span: RowSpan) -> Result<CallMade, Breakdown> {
        let blank = self.blanked(span.count)?;
        let given = fed_rows(fed, span, &vec![vec![0_i64]; span.count], 0)?;
        let blocks = names("f", "", self.sizes.layers);
        let wanted = WantedOutputs { read: &ANSWERS, kept: &blocks, processor: &self.processor, place: &self.place };
        let held = HeldCaches { old: &blank.old, recent: &blank.recent, layers: self.sizes.layers };
        decoded(self.prompter.as_mut().unwrap_or(&mut self.decoder), given, &held, &wanted)
    }

    fn blanked(&mut self, rows: usize) -> Result<BlankCaches, Breakdown> {
        let (wanted_rows, wanted_room) =
            ([i64::try_from(rows).unwrap_or(0)], [i64::try_from(self.sizes.room).unwrap_or(0)]);
        let rows_given = TensorRef::from_array_view(([1_usize], wanted_rows.as_slice())).map_err(fault)?;
        let room_given = TensorRef::from_array_view(([1_usize], wanted_room.as_slice())).map_err(fault)?;
        let mut made =
            self.blank.run(ort::inputs![ROWS_WANTED => rows_given, ROOM_WANTED => room_given]).map_err(fault)?;
        let old = taken(&mut made, &names("o", "", self.sizes.layers))?;
        let recent = taken(&mut made, &names("r", "", self.sizes.layers))?;
        Ok(BlankCaches { old, recent })
    }

    fn stacked(&mut self, gathered: &[DynValue], fresh: &[DynValue]) -> Result<Vec<DynValue>, Breakdown> {
        let pair = CachePair { first: gathered, second: fresh, block: "f", layers: self.sizes.layers };
        paired(&mut self.stack, &pair, [&self.processor, &self.place])
    }

    fn fold_recent(&mut self) -> Result<(), Breakdown> {
        let pair = CachePair { first: &self.old, second: &self.recent, block: "r", layers: self.sizes.layers };
        self.old = paired(&mut self.join, &pair, [&self.processor, &self.place])?;
        self.real.iter_mut().for_each(|row| row.extend(std::iter::repeat_n(1, self.sizes.room)));
        self.at = 0;
        Ok(())
    }
}

fn read_chosen(ids: Option<DynValue>, sure: Option<DynValue>) -> Result<WordsChosen, Breakdown> {
    let (Some(ids), Some(sure)) = (ids, sure) else { return Err(Breakdown::Shape(String::from("no word chosen"))) };
    let ids = ids.try_extract_tensor::<i64>().map_err(fault)?.1.to_vec();
    let sure = sure.try_extract_tensor::<f32>().map_err(fault)?.1.to_vec();
    Ok(WordsChosen { ids, sure })
}

pub struct Viewing {
    sight: Inner,
}

impl Viewing {
    pub fn open(runtime: &Runtime, graph: &Path, route: ReaderRoute) -> Result<Self, Breakdown> {
        Ok(Self { sight: opened(runtime, graph, route)? })
    }

    pub fn look(&mut self, batch: &PatchBatch) -> Result<Vec<Vec<f32>>, Breakdown> {
        let (rows, patches) = (batch.blocks.len(), batch.patches);
        let pixels = batch.values.len().checked_div(batch.real.len()).unwrap_or(0);
        let mut given = GivenValues::default();
        let values = batch.values.as_slice();
        given.give(PATCHES_INPUT, TensorRef::from_array_view(([rows, patches, pixels], values)).map_err(fault)?);
        let taps = batch.taps.as_slice();
        given.give(TAPS_INPUT, TensorRef::from_array_view(([rows, patches, TAPS_EACH], taps)).map_err(fault)?);
        let shares = batch.shares.as_slice();
        given.give(SHARES_INPUT, TensorRef::from_array_view(([rows, patches, TAPS_EACH], shares)).map_err(fault)?);
        let places = batch.places.as_slice();
        given.give(PLACES_INPUT, TensorRef::from_array_view(([rows, patches, PLACE_AXES], places)).map_err(fault)?);
        given.give(REAL_INPUT, TensorRef::from_array_view(([rows, patches], batch.real.as_slice())).map_err(fault)?);
        let mut outputs = given.run(&mut self.sight)?;
        let features = one(&mut outputs, FEATURES_INPUT)?;
        let flat = features.try_extract_tensor::<f32>().map_err(fault)?.1;
        let each = flat.len().checked_div(rows).unwrap_or(0).max(1);
        let width = each.checked_div(batch.blocks.iter().copied().max().unwrap_or(0)).unwrap_or(0);
        let kept = |row: &[f32], blocks: &usize| row.iter().take(blocks.saturating_mul(width)).copied().collect();
        Ok(flat.chunks(each).zip(&batch.blocks).map(|(row, blocks)| kept(row, blocks)).collect())
    }
}
