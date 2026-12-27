use std::collections::VecDeque;

use sift_core::looping::unlooped;
use sift_core::num::wide;
use sift_core::page::{PageEnd, PageTask};
use sift_proto::page::Picture;
use sift_proto::reading::{MOST_PAGE_TEXT, PageAtWork, PageMessage, PageText};

use crate::session::Breakdown;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageStep {
    Piece(String),
    End(PageEnd),
}

pub trait PagePlaces {
    fn fill(&mut self, place: usize, task: PageTask, picture: &Picture) -> Result<(), Breakdown>;
    fn step(&mut self, at_work: &[usize]) -> Result<Vec<PageStep>, Breakdown>;
    fn free(&mut self, place: usize);
    fn taken_a_turn(&self) -> usize {
        1
    }
}

#[derive(Debug)]
pub struct PagesUnread {
    pub ids: Vec<u64>,
    pub error: Breakdown,
}

struct PageWaiting {
    id: u64,
    task: PageTask,
    picture: Picture,
}

struct PageAtPlace {
    id: u64,
    text: String,
    tokens: u32,
}

pub struct PageLoop {
    places: Vec<Option<PageAtPlace>>,
    waiting: VecDeque<PageWaiting>,
    most_tokens: u32,
}

impl PageLoop {
    #[must_use]
    pub fn new(places: usize, most_tokens: u32) -> Self {
        Self { places: (0..places).map(|_| None).collect(), waiting: VecDeque::new(), most_tokens }
    }

    pub fn take(&mut self, id: u64, task: PageTask, picture: Picture) -> bool {
        let held = self.places.iter().flatten().count().saturating_add(self.waiting.len());
        let room = held < self.places.len();
        if room {
            self.waiting.push_back(PageWaiting { id, task, picture });
        }
        room
    }

    pub fn take_back(&mut self, id: u64, decoder: &mut dyn PagePlaces) -> bool {
        let waited = self.waiting.len();
        self.waiting.retain(|waiting| waiting.id != id);
        let mut held = self.waiting.len() < waited;
        for (place, at_work) in self.places.iter_mut().enumerate() {
            if at_work.as_ref().is_some_and(|page| page.id == id) {
                *at_work = None;
                decoder.free(place);
                held = true;
            }
        }
        held
    }

    #[must_use]
    pub fn idle(&self) -> bool {
        self.waiting.is_empty() && self.places.iter().all(Option::is_none)
    }

    #[must_use]
    pub fn at_work(&self) -> Vec<PageAtWork> {
        self.places.iter().flatten().map(|page| PageAtWork { id: page.id, tokens: page.tokens }).collect()
    }

    pub fn cleared(&mut self, decoder: &mut dyn PagePlaces) -> Vec<u64> {
        let mut ids = Vec::new();
        for (place, held) in self.places.iter_mut().enumerate() {
            if let Some(page) = held.take() {
                decoder.free(place);
                ids.push(page.id);
            }
        }
        ids
    }

    pub fn turn(&mut self, decoder: &mut dyn PagePlaces) -> Result<Vec<PageMessage>, PagesUnread> {
        let turned = self.seat(decoder).and_then(|()| self.stepped(decoder));
        turned.map_err(|PagesUnread { mut ids, error }| {
            if !error.harmless() {
                ids.extend(self.cleared(decoder));
                ids.extend(self.waiting.drain(..).map(|waiting| waiting.id));
            }
            PagesUnread { ids, error }
        })
    }

    fn stepped(&mut self, decoder: &mut dyn PagePlaces) -> Result<Vec<PageMessage>, PagesUnread> {
        let at_work: Vec<usize> =
            self.places.iter().enumerate().filter_map(|(place, held)| held.as_ref().map(|_| place)).collect();
        if at_work.is_empty() {
            return Ok(Vec::new());
        }
        let stepped = decoder.step(&at_work).and_then(|steps| {
            let (written, working) = (steps.len(), at_work.len());
            let uneven =
                || Breakdown::Shape(format!("the reader wrote for {written} pages where {working} are at work"));
            if written == working { Ok(steps) } else { Err(uneven()) }
        });
        let steps = match stepped {
            Ok(steps) => steps,
            Err(error) => return Err(PagesUnread { ids: self.cleared(decoder), error }),
        };
        let mut seen = Vec::new();
        for (place, written) in at_work.into_iter().zip(steps) {
            if let Some(ended) = self.note(place, written) {
                decoder.free(place);
                seen.push(ended);
            }
        }
        Ok(seen)
    }

    fn seat(&mut self, decoder: &mut dyn PagePlaces) -> Result<(), PagesUnread> {
        for _ in 0..decoder.taken_a_turn().clamp(1, self.places.len().max(1)) {
            let empty = self.places.iter_mut().enumerate().find(|(_, held)| held.is_none());
            let Some((free, place)) = empty else { return Ok(()) };
            let Some(PageWaiting { id, task, picture }) = self.waiting.pop_front() else { return Ok(()) };
            decoder.fill(free, task, &picture).map_err(|error| PagesUnread { ids: vec![id], error })?;
            *place = Some(PageAtPlace { id, text: String::new(), tokens: 0 });
        }
        Ok(())
    }

    fn note(&mut self, place: usize, written: PageStep) -> Option<PageMessage> {
        let most_tokens = self.most_tokens;
        let held = self.places.get_mut(place)?;
        let page = held.as_mut()?;
        let end = match written {
            PageStep::End(end) => Some(end),
            PageStep::Piece(piece) => {
                page.text.push_str(&piece);
                page.tokens = page.tokens.saturating_add(1);
                ended(page, most_tokens)
            }
        };
        let end = end?;
        let PageAtPlace { id, text, .. } = held.take()?;
        Some(PageMessage::Seen { id, seen: PageText { text, end } })
    }
}

fn ended(page: &mut PageAtPlace, most_tokens: u32) -> Option<PageEnd> {
    if let Some(kept) = unlooped(&page.text).map(str::len) {
        page.text.truncate(kept);
        return Some(PageEnd::InLoop);
    }
    let full = wide(page.text.len()) > MOST_PAGE_TEXT;
    if full {
        let kept = page.text.floor_char_boundary(usize::try_from(MOST_PAGE_TEXT).unwrap_or(usize::MAX));
        page.text.truncate(kept);
    }
    (full || page.tokens >= most_tokens).then_some(PageEnd::AtBound)
}
