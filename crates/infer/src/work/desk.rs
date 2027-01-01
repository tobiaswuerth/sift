use std::collections::VecDeque;

use sift_core::looping::unlooped;
use sift_core::num::at;
use sift_core::page::{DecoderTask, PageEnd};
use sift_proto::calls::CropAsked;
use sift_proto::page::Picture;
use sift_proto::reading::PageText;

use crate::asking::CropFitter;
use crate::patches::raster;
use crate::prompting::ReadingAsk;
use crate::regions::{ReadingSeats, RegionAsked, RegionReader, fitter_of, most_words};
use crate::session::Breakdown;

struct CropWaiting {
    call: u64,
    ask: ReadingAsk,
    picture: Picture,
}

const LOOKS_A_TEXT: usize = 8;

fn looks_after(reader: &RegionReader) -> usize {
    most_words(reader).div_euclid(LOOKS_A_TEXT).max(1)
}

struct SeatHeld {
    ticket: usize,
    call: u64,
    look_at: usize,
    repeats: bool,
}

pub struct CropJob {
    pub call: u64,
    pub crop: CropAsked,
    pub fitter: CropFitter,
}

impl CropJob {
    pub fn done(self) -> Result<CropAsked, Breakdown> {
        let CropAsked { task, picture } = self.crop;
        Ok(CropAsked { task, picture: self.fitter.fitted(picture)? })
    }
}

pub struct CropRead {
    pub call: u64,
    pub text: PageText,
}

pub struct DecoderDesk {
    reader: RegionReader,
    rows: usize,
    pool: VecDeque<CropWaiting>,
    seats: Option<ReadingSeats>,
    seated: Vec<SeatHeld>,
}

const fn ask_of(task: DecoderTask) -> ReadingAsk {
    match task {
        DecoderTask::Text | DecoderTask::Picture => ReadingAsk::Text,
        DecoderTask::Table => ReadingAsk::Table,
        DecoderTask::Formula => ReadingAsk::Formula,
        DecoderTask::Chart => ReadingAsk::Chart,
    }
}

fn asked(waiting: &CropWaiting) -> RegionAsked<'_> {
    RegionAsked { raster: raster(&waiting.picture), ask: waiting.ask }
}

impl DecoderDesk {
    #[must_use]
    pub const fn new(reader: RegionReader, rows: usize) -> Self {
        Self { reader, rows, pool: VecDeque::new(), seats: None, seated: Vec::new() }
    }

    #[must_use]
    pub fn takes(&self, crop: &CropAsked) -> bool {
        self.reader.takes(at(crop.picture.height()), at(crop.picture.width()))
    }

    #[must_use]
    pub const fn asked(&self, call: u64, crop: CropAsked) -> CropJob {
        CropJob { call, crop, fitter: fitter_of(&self.reader) }
    }

    pub fn admit(&mut self, call: u64, crop: CropAsked) {
        self.pool.push_back(CropWaiting { call, ask: ask_of(crop.task), picture: crop.picture });
    }

    pub fn withdraw(&mut self, call: u64) {
        self.pool.retain(|waiting| waiting.call != call);
    }

    #[must_use]
    pub fn waits(&self) -> bool {
        !self.pool.is_empty() || !self.seated.is_empty()
    }

    #[must_use]
    pub fn held(&self) -> Vec<u64> {
        self.seated.iter().map(|seated| seated.call).chain(self.pool.iter().map(|waiting| waiting.call)).collect()
    }

    pub fn turn(&mut self) -> Result<Vec<CropRead>, Breakdown> {
        let mut seats = match self.seats.take() {
            Some(held) => held,
            None => ReadingSeats::of(&mut self.reader, self.rows)?,
        };
        let fresh: Vec<CropWaiting> = self.pool.drain(..seats.free().min(self.pool.len())).collect();
        let (first, after) = (seats.fed(), looks_after(&self.reader));
        let tickets = fresh.iter().enumerate();
        self.seated.extend(tickets.map(|(at, crop)| SeatHeld {
            ticket: first.saturating_add(at),
            call: crop.call,
            look_at: after,
            repeats: false,
        }));
        let regions: Vec<RegionAsked<'_>> = fresh.iter().map(asked).collect();
        let mut read = Vec::new();
        for done in seats.turn(&mut self.reader, &regions)? {
            let Some(at) = self.seated.iter().position(|seated| seated.ticket == done.ticket) else { continue };
            let SeatHeld { call, .. } = self.seated.swap_remove(at);
            let written = self.reader.worded(&done.words)?;
            let once = unlooped(&written).map(str::to_owned);
            let end = match (&once, done.whole) {
                (Some(_), _) => PageEnd::InLoop,
                (None, true) => PageEnd::Whole,
                (None, false) => PageEnd::AtBound,
            };
            read.push(CropRead { call, text: PageText { text: once.unwrap_or(written), end } });
        }
        self.end_loops(&mut seats)?;
        self.seats = Some(seats);
        Ok(read)
    }

    fn end_loops(&mut self, seats: &mut ReadingSeats) -> Result<(), Breakdown> {
        let after = looks_after(&self.reader);
        for seated in &mut self.seated {
            let words = seats.written(seated.ticket);
            if words.len() < seated.look_at {
                continue;
            }
            seated.look_at = words.len().saturating_add(after);
            let repeats = unlooped(&self.reader.worded(words)?).is_some();
            if repeats && seated.repeats {
                seats.stop(seated.ticket);
            }
            seated.repeats = repeats;
        }
        Ok(())
    }
}
