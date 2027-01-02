use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::time::Duration;

use sift_encode::WorkerFault;
use sift_sched::chain::rouse;
use sift_store::failure::Failure;

use super::doubts::{BlamedPicture, Doubts, NextProof, weigh_loss};
use super::halt::ReadingHalt;
use super::in_hand::{DocumentsInHand, count_read, only_doubted};
use super::picture_at_model::{LookedAtAs, ModelSide, PictureAtModel, PictureProgress};
use super::pictures_at_model::{AskedAgain, PicturesAtModel, is_wanted};
use super::telling::ReaderTelling;
use super::wanted::{PictureTurn, none_drawn};
use super::witness::{WordsSeen, WrittenPage};
use crate::drawing_news::DrawnNews;
use crate::gained::COUNTED_AT_ONCE;
use crate::hold_queue::came_to_rest;
use crate::holding::count_pages;
use crate::page_reading::PageReading;
use crate::report::ReadingEnd;
use crate::run::checked;

const RECALL_LOOK: Duration = Duration::from_millis(50);

pub(super) struct PageReader<'a> {
    hand: DocumentsInHand<'a>,
    side: ModelSide<'a>,
    telling: ReaderTelling<'a>,
    at_model: PicturesAtModel,
    doubts: Doubts,
    undrawn: Option<String>,
    unserved: Option<String>,
}

impl<'a> PageReader<'a> {
    pub(super) fn new(hand: DocumentsInHand<'a>, side: ModelSide<'a>, telling: ReaderTelling<'a>) -> Self {
        let (at_model, doubts) = (PicturesAtModel::default(), Doubts::default());
        Self { hand, side, telling, at_model, doubts, undrawn: None, unserved: None }
    }

    pub(super) fn read(mut self) -> Option<ReadingEnd> {
        let most = self.hand.run.plan.every.min(RECALL_LOOK);
        loop {
            let news = self.hand.reading.mailbox.news(most);
            if self.hand.reading.mailbox.closed() || self.hand.run.stopped() {
                return None;
            }
            let stepped = self.step(news);
            self.telling.tell_losses(self.at_model.most_lost());
            match stepped {
                Ok(()) => {
                    self.telling.tell_pages();
                    tell_the_sync(&mut self);
                }
                Err(ReadingHalt::Store(failure)) => {
                    self.hand.run.stop(failure);
                    return None;
                }
                Err(ReadingHalt::Said(why)) => return Some(salvaged(self, ReadingEnd::Failed(why))),
                Err(ReadingHalt::Recalled(cause)) => return Some(salvaged(self, ReadingEnd::Recalled(cause))),
            }
        }
    }

    fn step(&mut self, news: VecDeque<DrawnNews>) -> Result<(), ReadingHalt> {
        let reading = self.hand.reading;
        (reading.plan.recall)().map_or(Ok(()), |cause| Err(ReadingHalt::Recalled(cause)))?;
        for one in news {
            match one {
                DrawnNews::OfDocument(told) => self.hand.hear(told, &self.side)?,
                DrawnNews::Halted(why) => self.undrawn = self.undrawn.take().or(Some(why)),
            }
        }
        while self.hand.open_next()? {}
        count_pages(self.hand.run, reading, COUNTED_AT_ONCE)?;
        self.go_on()?;
        self.collect()?;
        reading.holds.note_calls_out(self.at_model.calls_out());
        weigh_doubts(self)?;
        if self.undrawn.is_some() || self.unserved.is_some() {
            return nothing_comes(self).map_or(Ok(()), |why| Err(ReadingHalt::Said(why)));
        }
        let PageReading { desk, mailbox, .. } = reading;
        while desk.a_drawer_waits()
            && mailbox.empty()
            && let Some(window) = self.hand.next_window()
        {
            desk.order(window);
        }
        Ok(())
    }

    fn go_on(&mut self) -> Result<(), Failure> {
        let mut lost = self.at_model.hand_out(&self.side, &self.hand.wanted);
        while !lost
            && self.unserved.is_none()
            && !self.at_model.full(&self.side)
            && let Some(mut picture) = self.next()?
        {
            self.side.hand_out(&mut picture);
            lost = picture.lost();
            self.at_model.add(picture);
        }
        Ok(())
    }

    fn idle(&self) -> bool {
        self.at_model.none() && none_drawn(&self.hand.wanted)
    }

    fn next(&mut self) -> Result<Option<PictureAtModel>, Failure> {
        match self.at_model.next_again() {
            AskedAgain::NothingIs => {}
            AskedAgain::Waits => return Ok(None),
            AskedAgain::Next(one) => return Ok(Some(*one)),
        }
        let Some(drawn) = self.hand.wanted.next() else { return Ok(None) };
        let said = self.side.notes.said(&self.hand.run.collection, drawn.hash)?;
        self.doubts.witness.offer(|| WrittenPage { picture: drawn.picture.clone(), hash: drawn.hash });
        Ok(Some(PictureAtModel::of(drawn.hash, drawn.picture, &said)))
    }

    fn collect(&mut self) -> Result<(), ReadingHalt> {
        let mut left = self.at_model.take().into_iter();
        while let Some(one) = left.next() {
            if let Err(halted) = self.hear_of(one) {
                left.for_each(|other| self.at_model.add(other));
                return Err(halted);
            }
        }
        Ok(())
    }

    fn hear_of(&mut self, mut one: PictureAtModel) -> Result<(), ReadingHalt> {
        let asked = one.calls_out();
        self.side.collect(&mut one)?;
        if one.calls_out() < asked {
            self.hand.reading.mailbox.ring();
        }
        match one.take_progress() {
            PictureProgress::Open => self.at_model.add(one),
            PictureProgress::Done if one.looked_at_as == LookedAtAs::Page => {
                self.doubts.witness.hear(&one.hash, one.written);
                self.hand.finish(&one.hash);
            }
            PictureProgress::Done => {
                let next = self.doubts.proof_read(&one);
                self.prove(next)?;
            }
            PictureProgress::Lost(fault) if !is_wanted(&one, &self.hand.wanted) => self.telling.note_loss(&fault),
            PictureProgress::Lost(WorkerFault::Unreachable(reason) | WorkerFault::Unserved(reason)) => {
                self.unserved = Some(reason);
            }
            PictureProgress::Lost(fault) => self.recover(one, fault)?,
        }
        Ok(())
    }

    fn recover(&mut self, one: PictureAtModel, fault: WorkerFault) -> Result<(), ReadingHalt> {
        self.telling.note_loss(&fault);
        self.hand.reading.mailbox.ring();
        let one = one.after(&fault);
        match one.looked_at_as {
            LookedAtAs::Page => {}
            LookedAtAs::Control => {
                let next = self.doubts.control_lost(&fault);
                return self.prove(next);
            }
            LookedAtAs::Witness => {
                let left = one.runs.left();
                self.at_model.ask_first(one);
                return weigh_loss(left, &fault);
            }
        }
        self.doubts.witness.hear(&one.hash, WordsSeen::Nothing);
        self.doubts.witness.end();
        if one.runs.left() > 0 {
            self.at_model.ask_later(one);
            return Ok(());
        }
        self.hand.wanted.lay(&one.hash, PictureTurn::Doubted);
        let next = self.doubts.doubt(one.hash, fault);
        self.prove(next)
    }

    fn prove(&mut self, next: NextProof) -> Result<(), ReadingHalt> {
        if let Some(proof) = next? {
            self.at_model.ask_first(proof);
            self.hand.reading.mailbox.ring();
        }
        Ok(())
    }
}

fn tell_the_sync(reader: &mut PageReader<'_>) {
    let reading = reader.hand.reading;
    let (asks, rests) = (reader.telling.asks_to_write(), came_to_rest(&reading.holds));
    reading.asks_to_write.fetch_or(asks, Ordering::SeqCst);
    if asks || rests && reading.mailbox.files_met() {
        rouse(reader.hand.hand_over.chain);
    }
}

fn salvaged(reader: PageReader<'_>, end: ReadingEnd) -> ReadingEnd {
    let PageReader { mut hand, side, mut at_model, .. } = reader;
    let mut read = Vec::new();
    for mut one in at_model.take() {
        checked(hand.run, side.collect(&mut one), ());
        if matches!(one.take_progress(), PictureProgress::Done) && one.looked_at_as == LookedAtAs::Page {
            read.push(one.hash);
        }
    }
    for picture in &read {
        count_read(&mut hand, picture);
    }
    end
}

fn nothing_comes(reader: &PageReader<'_>) -> Option<String> {
    let unserved = reader.unserved.as_ref().filter(|_| reader.at_model.calls_out() == 0);
    unserved.or_else(|| reader.undrawn.as_ref().filter(|_| reader.idle())).cloned()
}

fn none_comes(reading: &PageReading) -> bool {
    reading.mailbox.files_met() && !reading.holds.any_waits()
}

fn weigh_doubts(reader: &mut PageReader<'_>) -> Result<(), ReadingHalt> {
    let wanted = &reader.hand.wanted;
    reader.doubts.leave_out(|picture| wanted.turn(picture).is_none());
    for BlamedPicture { hash, reason } in reader.doubts.proven() {
        reader.side.notes.refuse(hash, reason);
        reader.hand.finish(&hash);
    }
    let none_comes = reader.hand.full() || none_comes(reader.hand.reading);
    let last = reader.idle() && only_doubted(&reader.hand) && none_comes && reader.unserved.is_none();
    let unproven = reader.doubts.unproven().filter(|_| last);
    unproven.map_or(Ok(()), |why| Err(ReadingHalt::Said(why)))
}
