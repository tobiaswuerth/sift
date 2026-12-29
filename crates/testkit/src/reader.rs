use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::{awaited, locked};
use sift_core::page::{DecoderTask, PageEnd, PageView};
use sift_core::wire::Damaged;
use sift_encode::WorkerFault;
use sift_proto::calls::{CropAsked, OutlinedRegion};
use sift_proto::page::{PIXEL_BYTES, Picture};
use sift_proto::reading::PageText;

const LONGEST_WAIT: Duration = Duration::from_secs(8);
const HELD_PAUSE: Duration = Duration::from_millis(2);
const PICTURE_SIDE: u32 = 4;
const PAGE_LABEL: &str = "text";
const UNKNOWN_PAGE: &str = "the fake reader knows no such page";
const FIGURE_MARK: &str = " figure ";
pub const STRANGER: &str = "a picture of no page";
pub const REFUSED_PAGE: &str = "the fake reader refuses this page";
pub const READER_GONE: &str = "the model worker ended without an answer: run it by hand to see why";

#[derive(Clone, Debug)]
pub enum PageLot {
    Read(PageText),
    Refused,
    EndsOnce(PageText),
    Ends,
    Silent,
    Held(PageText),
}

#[must_use]
pub fn whole(text: &str) -> PageText {
    PageText { text: text.to_owned(), end: PageEnd::Whole }
}

#[must_use]
pub fn page_name(file: &str, number: u32) -> String {
    format!("{file} page {number}")
}

#[must_use]
pub fn figure_name(file: &str, number: u32, part: u32) -> String {
    format!("{file} page {number}{FIGURE_MARK}{part}")
}

#[must_use]
pub fn view_name(file: &str, view: &PageView) -> String {
    if view.part == 0 { page_name(file, view.page) } else { figure_name(file, view.page, view.part) }
}

pub fn describe_figure(fake: &ReaderFake, name: String, lot: PageLot) {
    locked(&fake.desk).lay(name, lot);
}

pub fn pictured(file: &str, number: u32) -> Result<Picture, Damaged> {
    shown_as(&page_name(file, number))
}

pub fn shown_as(name: &str) -> Result<Picture, Damaged> {
    Picture::new(PICTURE_SIDE, PICTURE_SIDE, pixels_of(name))
}

fn pixels_of(name: &str) -> Vec<u8> {
    let length = PICTURE_SIDE.saturating_mul(PICTURE_SIDE).saturating_mul(PIXEL_BYTES);
    let length = usize::try_from(length).unwrap_or_default();
    ContentHash::of(name.as_bytes()).bytes().iter().copied().cycle().take(length).collect()
}

#[must_use]
pub fn reading_model() -> ContentHash {
    ContentHash::of(b"the fake reading model")
}

#[must_use]
pub fn derived_text(picture: &Picture) -> String {
    let [one, two, three, four, ..] = *ContentHash::of(picture.pixels()).bytes();
    format!("picture {:08x}", u32::from_le_bytes([one, two, three, four]))
}

#[must_use]
pub fn page_region(picture: &Picture, text: String) -> OutlinedRegion {
    let side = |length: u32| f32::from(u16::try_from(length).unwrap_or(u16::MAX));
    let (width, height) = (side(picture.width()), side(picture.height()));
    let corners = [0.0, 0.0, width, 0.0, width, height, 0.0, height];
    let owed = picture.cropped(&corners).map(|_| DecoderTask::Text);
    let text = if owed.is_some() { String::new() } else { text };
    OutlinedRegion { label: PAGE_LABEL.to_owned(), corners, text, owed }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Freed {
    No,
    LetGo,
    Ended,
}

struct OpenPage {
    name: String,
    freed: Freed,
}

#[derive(Default)]
struct Desk {
    lots: BTreeMap<String, PageLot>,
    regions: BTreeMap<String, Vec<OutlinedRegion>>,
    asked: Vec<String>,
    begun: BTreeSet<String>,
    open: Vec<OpenPage>,
    let_go_ahead: BTreeSet<String>,
    most_open: usize,
    answered: usize,
    most_answered: Option<usize>,
}

impl Desk {
    fn lay(&mut self, name: String, lot: PageLot) {
        self.let_go_ahead.remove(&name);
        self.lots.insert(name, lot);
    }

    fn named(&self, picture: &Picture) -> Option<String> {
        let known = self.lots.keys().chain(self.regions.keys());
        let found = known.into_iter().find(|name| pixels_of(name) == picture.pixels()).cloned();
        found.or_else(|| self.lots.contains_key(STRANGER).then(|| STRANGER.to_owned()))
    }

    fn standing(&self) -> usize {
        self.open.iter().filter(|page| page.freed != Freed::Ended).count()
    }

    fn freed(&self, name: &str) -> Freed {
        self.open.iter().find(|page| page.name == name).map_or(Freed::No, |page| page.freed)
    }

    fn close(&mut self, name: &str) {
        if let Some(at) = self.open.iter().position(|page| page.name == name) {
            self.open.remove(at);
        }
    }

    fn lot_text(&self, name: &str) -> String {
        match self.lots.get(name) {
            Some(PageLot::Read(page) | PageLot::Held(page) | PageLot::EndsOnce(page)) => page.text.clone(),
            Some(PageLot::Refused | PageLot::Ends | PageLot::Silent) | None => String::new(),
        }
    }

    fn outlined(&mut self, picture: &Picture) -> Result<Vec<OutlinedRegion>, WorkerFault> {
        let unknown = || WorkerFault::Refused(UNKNOWN_PAGE.to_owned());
        let name = self.named(picture).ok_or_else(unknown)?;
        self.asked.push(name.clone());
        match self.lots.get(&name).cloned() {
            Some(PageLot::Refused) => return Err(WorkerFault::Refused(REFUSED_PAGE.to_owned())),
            Some(PageLot::Ends) => return Err(WorkerFault::Ended(READER_GONE.to_owned())),
            Some(PageLot::EndsOnce(text)) => {
                self.lots.insert(name, PageLot::Read(text));
                return Err(WorkerFault::Ended(READER_GONE.to_owned()));
            }
            Some(PageLot::Read(_) | PageLot::Held(_) | PageLot::Silent) | None => {}
        }
        let given = self.regions.get(&name).cloned();
        let regions = given.unwrap_or_else(|| vec![page_region(picture, self.lot_text(&name))]);
        if regions.iter().any(|region| region.owed.is_some()) {
            let freed = if self.let_go_ahead.remove(&name) { Freed::LetGo } else { Freed::No };
            self.open.push(OpenPage { name, freed });
            self.most_open = self.most_open.max(self.standing());
        }
        Ok(regions)
    }

    fn written(&mut self, crop: &CropAsked) -> Option<Result<PageText, WorkerFault>> {
        let gone = || Err(WorkerFault::Ended(READER_GONE.to_owned()));
        let Some(name) = self.named(&crop.picture) else { return Some(Ok(whole(&derived_text(&crop.picture)))) };
        self.begun.insert(name.clone());
        if self.most_answered.is_some_and(|most| self.answered >= most) {
            return None;
        }
        let written = match (self.lots.get(&name), self.freed(&name)) {
            (Some(PageLot::Held(_) | PageLot::Silent), Freed::Ended) | (Some(PageLot::Ends), _) => gone(),
            (Some(PageLot::Silent), Freed::No | Freed::LetGo) | (Some(PageLot::Held(_)), Freed::No) => return None,
            (Some(PageLot::Read(text) | PageLot::Held(text)), _) => Ok(text.clone()),
            (Some(PageLot::EndsOnce(text)), _) => {
                let text = text.clone();
                self.lots.insert(name.clone(), PageLot::Read(text));
                gone()
            }
            (Some(PageLot::Refused) | None, _) => Ok(whole(&derived_text(&crop.picture))),
        };
        self.close(&name);
        self.answered = self.answered.saturating_add(1);
        Some(written)
    }
}

pub struct ReaderFake {
    desk: Mutex<Desk>,
    changed: Condvar,
    places: usize,
}

impl ReaderFake {
    #[must_use]
    pub fn with(places: usize) -> Self {
        Self { desk: Mutex::default(), changed: Condvar::new(), places }
    }

    pub fn page(&self, file: &str, number: u32, lot: PageLot) -> Result<Picture, Damaged> {
        locked(&self.desk).lay(page_name(file, number), lot);
        pictured(file, number)
    }

    pub fn stranger(&self, lot: PageLot) {
        locked(&self.desk).lots.insert(STRANGER.to_owned(), lot);
    }

    pub fn regions(&self, name: &str, regions: Vec<OutlinedRegion>) {
        locked(&self.desk).regions.insert(name.to_owned(), regions);
    }

    pub fn let_go(&self, file: &str, number: u32) {
        let name = page_name(file, number);
        let mut desk = locked(&self.desk);
        for page in desk.open.iter_mut().filter(|page| page.name == name && page.freed == Freed::No) {
            page.freed = Freed::LetGo;
        }
        if desk.open.iter().all(|page| page.name != name) {
            desk.let_go_ahead.insert(name);
        }
        drop(desk);
        self.changed.notify_all();
    }

    pub fn end(&self) {
        for page in &mut locked(&self.desk).open {
            page.freed = Freed::Ended;
        }
        self.changed.notify_all();
    }

    #[must_use]
    pub fn asked(&self, count: usize) -> Vec<String> {
        let fewer = |desk: &mut Desk| desk.asked.len() < count;
        awaited(&self.changed, locked(&self.desk), LONGEST_WAIT, fewer).asked.clone()
    }

    #[must_use]
    pub fn most_side_by_side(&self) -> usize {
        locked(&self.desk).most_open
    }

    pub fn outlined(&self, picture: &Picture) -> Result<Vec<OutlinedRegion>, WorkerFault> {
        let outlined = locked(&self.desk).outlined(picture);
        self.changed.notify_all();
        outlined
    }

    pub fn written(&self, crop: &CropAsked) -> Option<Result<PageText, WorkerFault>> {
        let mut desk = locked(&self.desk);
        let written = desk.written(crop);
        self.changed.notify_all();
        if written.is_none() {
            drop(awaited(&self.changed, desk, HELD_PAUSE, |_| true));
        }
        written
    }
}

pub fn answer_at_most(fake: &ReaderFake, pages: usize) {
    locked(&fake.desk).most_answered = Some(pages);
}

pub fn being_written(fake: &ReaderFake, count: usize) -> Vec<String> {
    let fewer = |desk: &mut Desk| desk.begun.len() < count;
    let desk = awaited(&fake.changed, locked(&fake.desk), LONGEST_WAIT, fewer);
    desk.begun.iter().cloned().collect()
}

pub(crate) fn has_place(fake: &ReaderFake) -> bool {
    locked(&fake.desk).standing() < fake.places
}
