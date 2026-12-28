use std::collections::BTreeMap;
use std::ops::ControlFlow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_convert::{ConvertFault, GivePage, PageDrawer};
use sift_core::held::locked;
use sift_core::num::at;
use sift_core::page::PageView;
use sift_proto::converting::Sent;
use sift_proto::page::{DrawnPage, PIXEL_BYTES, PagesWanted};
use sift_sync::{Drawers, OpenDrawer};

use crate::clock::Occurrence;
use crate::reader::{page_name, shown_as, view_name};

const USED_AFTER_ITS_END: &str = "the fake drawer was used after its end";
const SHADE: u8 = 200;
const UNWANTED: &str = "the fake drawer is ended: its pages are wanted no more";
pub const LARGE_SIDE: u32 = 2_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DrawLot {
    Like { file: String, number: u32 },
    Narrow { file: String, number: u32 },
    Blank,
    Large,
    Misshapen,
    Undrawn(String),
    Stops(ConvertFault),
    StopsOnce(ConvertFault),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowCall {
    pub name: String,
    pub pages: Vec<u32>,
    pub longest: u16,
    pub path: Option<String>,
}

#[derive(Default)]
struct DrawRoom {
    lots: BTreeMap<String, DrawLot>,
    events: BTreeMap<String, Occurrence>,
    refusals: BTreeMap<String, ConvertFault>,
    calls: Vec<WindowCall>,
    opened: u64,
    offered: u64,
    given: u64,
    closed: Option<ConvertFault>,
}

#[derive(Default)]
pub struct DrawerFake {
    room: Mutex<DrawRoom>,
}

struct OneDrawer {
    fake: Arc<DrawerFake>,
    ended: AtomicBool,
}

impl DrawerFake {
    pub fn page(&self, name: &str, number: u32, lot: DrawLot) {
        locked(&self.room).lots.insert(page_name(name, number), lot);
    }

    pub fn figure(&self, name: String, lot: DrawLot) {
        locked(&self.room).lots.insert(name, lot);
    }

    pub fn at_page(&self, name: &str, number: u32, event: Occurrence) {
        locked(&self.room).events.insert(page_name(name, number), event);
    }

    pub fn refuse_file(&self, name: &str, fault: ConvertFault) {
        locked(&self.room).refusals.insert(name.to_owned(), fault);
    }

    pub fn close(&self, fault: ConvertFault) {
        locked(&self.room).closed = Some(fault);
    }

    pub fn calls(&self) -> Vec<WindowCall> {
        locked(&self.room).calls.clone()
    }

    pub fn opened(&self) -> u64 {
        locked(&self.room).opened
    }

    fn count(&self, count: impl FnOnce(&mut DrawRoom)) {
        count(&mut locked(&self.room));
    }

    pub fn offered(&self) -> u64 {
        locked(&self.room).offered
    }

    pub fn given(&self) -> u64 {
        locked(&self.room).given
    }
}

#[must_use]
pub fn drawers(fake: &Arc<DrawerFake>, count: usize, version: u64) -> Drawers {
    let held = Arc::clone(fake);
    let open: Arc<OpenDrawer> = Arc::new(move || {
        let mut room = locked(&held.room);
        if let Some(fault) = room.closed.clone() {
            return Err(fault);
        }
        room.opened = room.opened.saturating_add(1);
        drop(room);
        let drawer: Box<dyn PageDrawer> =
            Box::new(OneDrawer { fake: Arc::clone(&held), ended: AtomicBool::new(false) });
        Ok(drawer)
    });
    Drawers { open, count, version }
}

fn drawn(view: &PageView, side: u32, first: u8) -> DrawnPage {
    let others = at(side.saturating_mul(side).saturating_mul(PIXEL_BYTES)).saturating_sub(1);
    let pixels = [vec![first], vec![SHADE; others]].concat();
    DrawnPage { number: view.page, part: view.part, width: side, height: side, pixels }
}

fn looking(shown: &str, view: &PageView) -> Result<DrawnPage, ConvertFault> {
    let picture = shown_as(shown).map_err(|_damaged| ConvertFault::Refused("is no picture".to_owned()))?;
    let (width, height) = (picture.width(), picture.height());
    Ok(DrawnPage { number: view.page, part: view.part, width, height, pixels: picture.pixels().to_vec() })
}

fn narrow(page: DrawnPage) -> DrawnPage {
    DrawnPage { width: 1, height: page.width.saturating_mul(page.height), ..page }
}

impl OneDrawer {
    fn ended(&self, fault: ConvertFault) -> ConvertFault {
        if fault.ends_worker() {
            self.ended.store(true, Ordering::SeqCst);
        }
        fault
    }

    fn drawn(&self, name: &str, view: &PageView) -> Result<Result<DrawnPage, ConvertFault>, ConvertFault> {
        let page = view_name(name, view);
        let mut room = locked(&self.fake.room);
        let (event, lot) = (room.events.remove(&page), room.lots.get(&page).cloned());
        if matches!(lot, Some(DrawLot::StopsOnce(_))) {
            room.lots.remove(&page);
        }
        drop(room);
        if let Some(event) = event {
            event();
        }
        match lot {
            None => Ok(looking(&page, view)),
            Some(DrawLot::Like { file, number: shown }) => Ok(looking(&page_name(&file, shown), view)),
            Some(DrawLot::Narrow { file, number: shown }) => Ok(looking(&page_name(&file, shown), view).map(narrow)),
            Some(DrawLot::Blank) => Ok(Ok(drawn(view, 2, SHADE))),
            Some(DrawLot::Large) => Ok(Ok(drawn(view, LARGE_SIDE, u8::try_from(view.page).unwrap_or_default()))),
            Some(DrawLot::Misshapen) => Ok(Ok(DrawnPage { width: 9, ..drawn(view, 2, SHADE) })),
            Some(DrawLot::Undrawn(reason)) => Ok(Err(ConvertFault::Refused(reason))),
            Some(DrawLot::Stops(fault) | DrawLot::StopsOnce(fault)) => Err(self.ended(fault)),
        }
    }
}

impl PageDrawer for OneDrawer {
    fn draw(&self, name: &str, sent: &Sent, wanted: &PagesWanted, give: &mut GivePage<'_>) -> Result<(), ConvertFault> {
        let within = if wanted.within.is_empty() { String::new() } else { format!("#{}", wanted.within) };
        let name = format!("{name}{within}");
        let path = if let Sent::Path { path, .. } = sent { Some(path.clone()) } else { None };
        let call = WindowCall {
            name: name.clone(),
            pages: wanted.pages.iter().map(|view| view.page).collect(),
            longest: wanted.longest,
            path,
        };
        let mut room = locked(&self.fake.room);
        room.calls.push(call);
        let refusal = room.refusals.get(&name).cloned();
        drop(room);
        if self.ended.load(Ordering::SeqCst) {
            return Err(ConvertFault::Ended(USED_AFTER_ITS_END.to_owned()));
        }
        if let Some(fault) = refusal {
            return Err(self.ended(fault));
        }
        for view in &wanted.pages {
            let page = self.drawn(&name, view)?;
            self.fake.count(|held| held.offered = held.offered.saturating_add(1));
            let ended = give(view, page);
            self.fake.count(|held| held.given = held.given.saturating_add(1));
            if ended == ControlFlow::Break(()) && wanted.pages.last() != Some(view) {
                return Err(self.ended(ConvertFault::Ended(UNWANTED.to_owned())));
            }
        }
        Ok(())
    }
}

#[must_use]
pub const fn late() -> ConvertFault {
    ConvertFault::Late(Duration::from_secs(5))
}
