use std::path::Path;

use ort::value::TensorRef;

use crate::patches::{PLACE_AXES, PatchBatch, TAPS_EACH};
use crate::reader_engines::EnginePart;
use crate::session::decoding::{FEATURES_INPUT, GivenValues, REAL_INPUT, one};
use crate::session::opening::{PartGraph, PartSession, ReaderRoute, opened};
use crate::session::vectors::sound;
use crate::session::{Breakdown, Runtime, fault};

pub(crate) const PATCHES_INPUT: &str = "patches";
pub(crate) const TAPS_INPUT: &str = "taps";
pub(crate) const SHARES_INPUT: &str = "shares";
pub(crate) const PLACES_INPUT: &str = "places";

pub struct Viewing {
    sight: PartSession,
}

impl Viewing {
    pub fn open(runtime: &Runtime, graph: &Path, route: ReaderRoute<'_>) -> Result<Self, Breakdown> {
        Ok(Self { sight: opened(runtime, PartGraph { part: EnginePart::Sight.folder(), graph }, route)? })
    }

    pub fn look(&mut self, batch: &PatchBatch) -> Result<Vec<Vec<f32>>, Breakdown> {
        let (rows, patches) = (batch.blocks.len(), batch.patches);
        let pixels = batch.values.len().checked_div(batch.real.len()).unwrap_or(0);
        let mut given = GivenValues::default();
        let values = batch.values.as_slice();
        given.give(PATCHES_INPUT, TensorRef::from_array_view(([rows, patches, pixels], values)).map_err(fault)?);
        if !batch.taps.is_empty() {
            let tapped = [rows, patches, TAPS_EACH];
            given.give(TAPS_INPUT, TensorRef::from_array_view((tapped, batch.taps.as_slice())).map_err(fault)?);
            given.give(SHARES_INPUT, TensorRef::from_array_view((tapped, batch.shares.as_slice())).map_err(fault)?);
        }
        let places = batch.places.as_slice();
        given.give(PLACES_INPUT, TensorRef::from_array_view(([rows, patches, PLACE_AXES], places)).map_err(fault)?);
        given.give(REAL_INPUT, TensorRef::from_array_view(([rows, patches], batch.real.as_slice())).map_err(fault)?);
        let mut outputs = given.run(&mut self.sight)?;
        let features = one(&mut outputs, FEATURES_INPUT)?;
        let (sides, flat) = features.try_extract_tensor::<f32>().map_err(fault)?;
        let each = flat.len().checked_div(rows).unwrap_or(0).max(1);
        let width = sides.last().and_then(|width| usize::try_from(*width).ok()).unwrap_or(0);
        let kept = |row: &[f32], blocks: &usize| sound(row.get(..blocks.saturating_mul(width)).unwrap_or(row));
        flat.chunks(each).zip(&batch.blocks).map(|(row, blocks)| kept(row, blocks)).collect()
    }
}
