use ort::value::{DynValue, Tensor};

use super::decoding::{Decoding, FoldSpans, GivenValues, RowSpan, TokensFed, WordsChosen, kept, names, tally};
use super::seating::SeatFault;
use super::{Breakdown, fault};

pub(crate) const PADDING_FRESH_INPUT: &str = "padding_fresh";
pub(crate) const SEATS_INPUT: &str = "seats_taken";

pub struct SeatsFilled<'a> {
    pub seats: &'a [usize],
    pub idle: &'a [usize],
    pub fed: &'a TokensFed<'a>,
}

struct FreshRows {
    chosen: WordsChosen,
    caches: Vec<DynValue>,
}

pub fn begin(decoding: &mut Decoding, seats: usize) -> Result<(), Breakdown> {
    let blank = decoding.blanked(seats)?;
    decoding.old = blank.old;
    decoding.recent = blank.recent;
    decoding.valid = vec![0; seats];
    decoding.length = 1;
    decoding.at = 0;
    Ok(())
}

fn fold_around(decoding: &mut Decoding, resting: [&[usize]; 2], fresh: usize) -> Result<(), Breakdown> {
    let room = decoding.sizes.room;
    let rests = |row: &usize| resting.iter().any(|rows| rows.contains(row));
    if decoding.at != room && !(0..decoding.valid.len()).all(|row| rests(&row)) {
        return Err(Breakdown::Seating(SeatFault::Midway { at: decoding.at }));
    }
    let gained = if decoding.at == room { room } else { 0 };
    for (row, held) in decoding.valid.iter_mut().enumerate() {
        *held = if rests(&row) { 0 } else { held.saturating_add(gained) };
    }
    let longest = decoding.valid.iter().copied().max().unwrap_or(0);
    let length = longest.max(room).max(fresh).saturating_add(1);
    let joined = decoding.length.saturating_add(room);
    let padding = length.saturating_sub(joined).saturating_add(1);
    let dropped = joined.saturating_sub(length).saturating_add(1);
    decoding.fold_recent(FoldSpans { padding, dropped })?;
    decoding.length = length;
    Ok(())
}

pub fn fold(decoding: &mut Decoding, idle: &[usize]) -> Result<(), Breakdown> {
    fold_around(decoding, [idle, &[]], 0)
}

fn fresh_rows(decoding: &mut Decoding, fed: &TokensFed<'_>) -> Result<FreshRows, Breakdown> {
    let rows = fed.ids.len().checked_div(fed.tokens).unwrap_or(0);
    let each = decoding.sizes.prompt_rows.clamp(1, rows.max(1));
    let mut chosen = WordsChosen { ids: Vec::with_capacity(rows), sure: Vec::with_capacity(rows) };
    let mut caches: Vec<DynValue> = Vec::new();
    for first in (0..rows).step_by(each) {
        let span = RowSpan { first, count: each.min(rows.saturating_sub(first)) };
        let made = decoding.prompt_part(fed, span)?;
        chosen.ids.extend(made.chosen.ids);
        chosen.sure.extend(made.chosen.sure);
        caches = if caches.is_empty() { made.caches } else { decoding.stacked(&caches, &made.caches)? };
    }
    Ok(FreshRows { chosen, caches })
}

pub fn reseat(decoding: &mut Decoding, filled: &SeatsFilled<'_>) -> Result<WordsChosen, Breakdown> {
    let tokens = filled.fed.tokens.max(1);
    let fresh = fresh_rows(decoding, filled.fed)?;
    fold_around(decoding, [filled.idle, filled.seats], tokens)?;
    for (seat, real) in filled.seats.iter().zip(filled.fed.real.chunks(tokens)) {
        let Some(held) = decoding.valid.get_mut(*seat) else { continue };
        *held = real.iter().filter(|own| **own > 0).count();
    }
    let seats: Vec<i64> = filled.seats.iter().map(|seat| i64::try_from(*seat).unwrap_or(0)).collect();
    let layers = decoding.sizes.layers;
    let mut given = GivenValues::default();
    given.lend(names("o", "", layers), &decoding.old);
    given.lend(names("f", "", layers), &fresh.caches);
    given.give(PADDING_FRESH_INPUT, tally(decoding.length.saturating_sub(tokens))?);
    given.give(SEATS_INPUT, Tensor::from_array(([seats.len(), 1], seats)).map_err(fault)?);
    decoding.old = kept(&mut decoding.seat, given, layers, [&decoding.processor, &decoding.place])?;
    Ok(fresh.chosen)
}
