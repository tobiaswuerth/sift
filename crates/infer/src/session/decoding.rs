use std::borrow::Cow;
use std::path::Path;

use ort::session::{Session as Inner, SessionInputValue};
use ort::value::{DynValue, TensorRef};

use sift_model::formula::TOKEN_INPUT;

use crate::patches::{PLACE_AXES, PatchBatch, TAPS_EACH};
use crate::prompting::{PLACE_NUMBERS, PromptBatch};
use crate::session::{Breakdown, CPU_PLAN, Runtime, fault};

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

pub(crate) fn cache_name(block: &str, part: &str, number: usize) -> String {
    format!("{block}{part}{number}")
}

pub struct ReaderFiles<'a> {
    pub decoder: &'a Path,
    pub join: &'a Path,
    pub blank: &'a Path,
    pub sight: &'a Path,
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

pub struct Decoding {
    decoder: Inner,
    join: Inner,
    blank: Inner,
    layers: usize,
    room: usize,
    old: Vec<DynValue>,
    recent: Vec<DynValue>,
    real: Vec<Vec<i64>>,
    at: usize,
}

#[derive(Default)]
struct GivenValues<'v> {
    names: Vec<Cow<'static, str>>,
    values: Vec<SessionInputValue<'v>>,
}

impl<'v> GivenValues<'v> {
    fn give(&mut self, name: &'static str, value: impl Into<SessionInputValue<'v>>) {
        self.names.push(Cow::Borrowed(name));
        self.values.push(value.into());
    }

    fn lend(&mut self, wanted: Vec<String>, held: &'v [DynValue]) {
        self.names.extend(wanted.into_iter().map(Cow::Owned));
        self.values.extend(held.iter().map(SessionInputValue::from));
    }

    fn run(self, session: &mut Inner) -> Result<ort::session::SessionOutputs<'_>, Breakdown> {
        let paired: Vec<_> = self.names.into_iter().zip(self.values).collect();
        session.run(paired).map_err(fault)
    }
}

fn opened(runtime: &Runtime, graph: &Path) -> Result<Inner, Breakdown> {
    let builder = Inner::builder(&runtime.environment).map_err(fault)?;
    let builder = builder.with_optimization_level(CPU_PLAN.optimisation).map_err(fault)?;
    let mut builder = builder.with_intra_threads(runtime.threads).map_err(fault)?;
    builder.commit_from_file(graph).map_err(fault)
}

fn names(block: &str, ending: &str, layers: usize) -> Vec<String> {
    let pair = |number: usize| CACHE_PARTS.map(|part| format!("{}{ending}", cache_name(block, part, number)));
    (0..layers).flat_map(pair).collect()
}

fn one(outputs: &mut ort::session::SessionOutputs<'_>, name: &str) -> Result<DynValue, Breakdown> {
    outputs.remove(name).ok_or_else(|| Breakdown::Shape(format!("no output {name}")))
}

fn taken(outputs: &mut ort::session::SessionOutputs<'_>, wanted: &[String]) -> Result<Vec<DynValue>, Breakdown> {
    wanted.iter().map(|name| one(outputs, name)).collect()
}

impl Decoding {
    pub fn open(runtime: &Runtime, files: &ReaderFiles<'_>, layers: usize, room: usize) -> Result<Self, Breakdown> {
        let (decoder, join) = (opened(runtime, files.decoder)?, opened(runtime, files.join)?);
        let blank = opened(runtime, files.blank)?;
        Ok(Self { decoder, join, blank, layers, room, old: Vec::new(), recent: Vec::new(), real: Vec::new(), at: 0 })
    }

    pub fn prompt(&mut self, fed: &TokensFed<'_>) -> Result<WordsChosen, Breakdown> {
        let rows = fed.ids.len().checked_div(fed.tokens).unwrap_or(0);
        let (wanted_rows, wanted_room) = ([i64::try_from(rows).unwrap_or(0)], [i64::try_from(self.room).unwrap_or(0)]);
        let rows_given = TensorRef::from_array_view(([1_usize], wanted_rows.as_slice())).map_err(fault)?;
        let room_given = TensorRef::from_array_view(([1_usize], wanted_room.as_slice())).map_err(fault)?;
        let mut made =
            self.blank.run(ort::inputs![ROWS_WANTED => rows_given, ROOM_WANTED => room_given]).map_err(fault)?;
        self.old = taken(&mut made, &names("o", "", self.layers))?;
        self.recent = taken(&mut made, &names("r", "", self.layers))?;
        drop(made);
        self.real = vec![vec![0]; rows];
        self.at = 0;
        let chosen = self.call(fed, "f")?;
        self.real = fed.real.chunks(fed.tokens.max(1)).map(<[i64]>::to_vec).collect();
        Ok(chosen)
    }

    pub fn step(&mut self, fed: &TokensFed<'_>) -> Result<WordsChosen, Breakdown> {
        if self.at == self.room {
            self.fold_recent()?;
        }
        let chosen = self.call(fed, "r")?;
        self.at = self.at.saturating_add(1);
        Ok(chosen)
    }

    fn fold_recent(&mut self) -> Result<(), Breakdown> {
        let mut given = GivenValues::default();
        given.lend(names("o", "", self.layers), &self.old);
        given.lend(names("r", "", self.layers), &self.recent);
        let mut joined = given.run(&mut self.join)?;
        let old = taken(&mut joined, &names("o", "_out", self.layers))?;
        drop(joined);
        self.old = old;
        self.real.iter_mut().for_each(|row| row.extend(std::iter::repeat_n(1, self.room)));
        self.at = 0;
        Ok(())
    }

    fn call(&mut self, fed: &TokensFed<'_>, kept: &str) -> Result<WordsChosen, Breakdown> {
        let (rows, tokens) = (self.real.len(), fed.tokens);
        let grid = [rows, tokens];
        let fresh = fed.real.chunks(tokens.max(1));
        let real: Vec<i64> =
            self.real.iter().zip(fresh).flat_map(|(held, new)| held.iter().chain(new).copied()).collect();
        let held = real.len().checked_div(rows).unwrap_or(0);
        let width = fed.features.len().checked_div(fed.ids.len()).unwrap_or(0);
        let at = [i64::try_from(self.at).unwrap_or(0)];
        let mut given = GivenValues::default();
        given.give(TOKEN_INPUT, TensorRef::from_array_view((grid, fed.ids)).map_err(fault)?);
        given.give(FEATURES_INPUT, TensorRef::from_array_view(([rows, tokens, width], fed.features)).map_err(fault)?);
        given.give(PICTURED_INPUT, TensorRef::from_array_view((grid, fed.pictured)).map_err(fault)?);
        let placed = TensorRef::from_array_view(([PLACE_NUMBERS, rows, tokens], fed.positions)).map_err(fault)?;
        given.give(POSITIONS_INPUT, placed);
        given.give(REAL_INPUT, TensorRef::from_array_view(([rows, held], real.as_slice())).map_err(fault)?);
        given.give(AT_INPUT, TensorRef::from_array_view(([1_usize], at.as_slice())).map_err(fault)?);
        given.lend(names("o", "", self.layers), &self.old);
        given.lend(names("r", "", self.layers), &self.recent);
        let mut outputs = given.run(&mut self.decoder)?;
        let chosen = read_chosen(&mut outputs)?;
        let ending = if kept == "r" { "_out" } else { "" };
        let caches = taken(&mut outputs, &names(kept, ending, self.layers))?;
        drop(outputs);
        if kept == "r" {
            self.recent = caches;
        } else {
            self.old = caches;
        }
        Ok(chosen)
    }
}

fn read_chosen(outputs: &mut ort::session::SessionOutputs<'_>) -> Result<WordsChosen, Breakdown> {
    let (ids, sure) = (one(outputs, CHOSEN_OUTPUT)?, one(outputs, SURE_OUTPUT)?);
    let ids = ids.try_extract_tensor::<i64>().map_err(fault)?.1.to_vec();
    let sure = sure.try_extract_tensor::<f32>().map_err(fault)?.1.to_vec();
    Ok(WordsChosen { ids, sure })
}

pub struct Viewing {
    sight: Inner,
}

impl Viewing {
    pub fn open(runtime: &Runtime, graph: &Path) -> Result<Self, Breakdown> {
        Ok(Self { sight: opened(runtime, graph)? })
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
