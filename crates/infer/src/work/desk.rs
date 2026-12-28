use std::collections::VecDeque;

use sift_core::looping::unlooped;
use sift_core::page::{DecoderTask, PageEnd};
use sift_proto::calls::CropAsked;
use sift_proto::page::Picture;
use sift_proto::reading::PageText;

use crate::patches::Raster;
use crate::prompting::ReadingAsk;
use crate::regions::{ReadingSeats, RegionAsked, RegionReader};
use crate::session::Breakdown;

pub const MOST_POOLED: usize = 1 << 10;

struct CropWaiting {
    call: u64,
    ask: ReadingAsk,
    picture: Picture,
}

struct SeatHeld {
    ticket: usize,
    call: u64,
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

fn far(side: u32) -> usize {
    usize::try_from(side).unwrap_or(usize::MAX)
}

fn asked(waiting: &CropWaiting) -> RegionAsked<'_> {
    let picture = &waiting.picture;
    let raster = Raster { height: far(picture.height()), width: far(picture.width()), pixels: picture.pixels() };
    RegionAsked { raster, ask: waiting.ask }
}

impl DecoderDesk {
    #[must_use]
    pub const fn new(reader: RegionReader, rows: usize) -> Self {
        Self { reader, rows, pool: VecDeque::new(), seats: None, seated: Vec::new() }
    }

    #[must_use]
    pub fn takes(&self, crop: &CropAsked) -> bool {
        self.pool.len() < MOST_POOLED && self.reader.takes(far(crop.picture.height()), far(crop.picture.width()))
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
        let first = seats.fed();
        let tickets = fresh.iter().enumerate();
        self.seated.extend(tickets.map(|(at, crop)| SeatHeld { ticket: first.saturating_add(at), call: crop.call }));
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
        self.seats = Some(seats);
        Ok(read)
    }
}
