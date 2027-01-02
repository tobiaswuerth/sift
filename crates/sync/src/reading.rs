use std::collections::HashMap;
use std::sync::Arc;

use sift_sched::chain::{Chain, rouse};
use sift_sched::pool::{Lost, unbroken};

use crate::drawing_news::DrawnNews;
use crate::page_reading::PageReading;
use crate::plan::ReadingModels;
use crate::report::{Heard, ReadingEnd};
use crate::run::Run;
use crate::work::Work;

mod halt;
mod links_lost;
mod drawer_at_hand;
mod drawing;
mod witness;
mod reading_notes;
mod picture_at_model;
mod wanted;
mod pictures_at_model;
mod doubts;
mod telling;
mod document_in_hand;
mod next_window;
mod hand_over;
mod lacking_readings;
mod in_hand;
mod reader;

use drawer_at_hand::DrawingHalt;
use drawing::Drawing;
use hand_over::HandOver;
use in_hand::DocumentsInHand;
use lacking_readings::LackingReadings;
use picture_at_model::ModelSide;
use reader::PageReader;
use reading_notes::ReadingNotes;
use telling::ReaderTelling;
use wanted::WantedPictures;

const READING_BROKE: &str = "the reading of pages stopped on an internal error: sync again";

pub(crate) struct ReadBeside<'a> {
    pub(crate) reading: &'a PageReading,
    pub(crate) models: &'a ReadingModels,
}

pub(crate) struct Finishing<'a> {
    pub(crate) reading: &'a PageReading,
}

impl Drop for Finishing<'_> {
    fn drop(&mut self) {
        self.reading.close();
    }
}

pub(crate) fn draw(run: &Run, reading: &PageReading) {
    let why = match unbroken(|| Drawing { run, reading }.draw()) {
        Ok(Ok(())) => return,
        Ok(Err(DrawingHalt { why })) => why,
        Err(Lost::Broke(_)) => READING_BROKE.to_owned(),
    };
    reading.mailbox.tell(DrawnNews::Halted(why));
}

pub(crate) fn read(run: &Run, beside: &ReadBeside<'_>, chain: &Arc<Chain<Work>>, hear: &(dyn Fn(Heard) + Sync)) {
    let ReadBeside { reading, models } = *beside;
    let mailbox = Arc::clone(&reading.mailbox);
    let bell = Arc::new(move || mailbox.ring());
    let ReadingModels { models, identity } = models;
    let notes = ReadingNotes { unpublished: &run.unpublished_readings, readers: *identity };
    let hand = DocumentsInHand {
        run,
        reading,
        wanted: WantedPictures::on(&reading.room),
        documents: HashMap::new(),
        lacking: LackingReadings::of(run, reading.by()),
        hand_over: HandOver { run, chain },
    };
    let (side, telling) = (ModelSide { models, notes, bell }, ReaderTelling::of(run, reading, hear));
    let why = unbroken(|| PageReader::new(hand, side, telling).read());
    match why.unwrap_or_else(|Lost::Broke(_)| Some(ReadingEnd::Failed(READING_BROKE.to_owned()))) {
        Some(end) => reading.end(end),
        None => reading.close(),
    }
    rouse(chain);
}
