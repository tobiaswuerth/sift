use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::{locked, nap};
use sift_core::page::{DecoderTask, PageEnd};
use sift_core::page_described::described_text;
use sift_core::page_text::{RegionSaid, page_text};
use sift_proto::calls::{CropAsked, OutlinedRegion};
use sift_proto::page::Picture;
use sift_proto::reading::PageText;

use crate::fault::WorkerFault;
use crate::role::{Decoder, Forthcoming, Outliner, Submitted};

pub const MOST_PAGE_CROPS: usize = 1 << 12;
const REGION_BREAK: &str = "\n\n";
const PAGE_UNOUTLINED: &str = "the model answered no regions for the page: use the same sift on both ends";

pub struct PageLooker {
    pub outliner: Arc<dyn Outliner>,
    pub reader: Arc<dyn Decoder>,
    pub describer: Option<Arc<dyn Decoder>>,
    pub lined: bool,
}

struct CropOwed {
    region: usize,
    crop: CropAsked,
}

struct CropSent {
    region: usize,
    pictured: bool,
    written: Submitted<PageText>,
    crop: CropAsked,
}

struct CropPlaced {
    region: usize,
    pictured: bool,
}

struct RegionsRead {
    regions: Vec<OutlinedRegion>,
    owed: VecDeque<CropOwed>,
    sent: Vec<CropSent>,
    texts: BTreeMap<usize, String>,
    end: PageEnd,
}

enum LookState {
    Outlining(Submitted<Vec<Vec<OutlinedRegion>>>),
    Reading(RegionsRead),
    Done(Result<PageText, WorkerFault>),
}

struct PageLooking {
    looker: Arc<PageLooker>,
    picture: Picture,
    state: Mutex<LookState>,
}

const fn worse(one: PageEnd, other: PageEnd) -> PageEnd {
    match (one, other) {
        (PageEnd::InLoop, _) | (_, PageEnd::InLoop) => PageEnd::InLoop,
        (PageEnd::AtBound, _) | (_, PageEnd::AtBound) => PageEnd::AtBound,
        (PageEnd::Whole, PageEnd::Whole) => PageEnd::Whole,
    }
}

impl PageLooker {
    fn decoder(&self, task: DecoderTask) -> &dyn Decoder {
        let describing = self.describer.as_deref().filter(|_| task == DecoderTask::Picture);
        describing.unwrap_or_else(|| self.reader.as_ref())
    }

    fn joined(&self, read: &RegionsRead) -> PageText {
        let RegionsRead { regions, texts, end, .. } = read;
        let written = |place: usize| texts.get(&place).map(String::as_str).filter(|text| !text.trim().is_empty());
        let text = if self.lined {
            let said = regions.iter().enumerate().map(|(place, region)| RegionSaid {
                label: &region.label,
                corners: region.corners,
                text: written(place).unwrap_or(&region.text),
            });
            page_text(&said.collect::<Vec<RegionSaid<'_>>>()).text
        } else {
            let pieces = (0..regions.len()).filter_map(written);
            pieces.flat_map(|piece| [piece, REGION_BREAK]).collect()
        };
        PageText { text, end: *end }
    }

    pub fn look(self: &Arc<Self>, picture: Picture) -> Result<Submitted<PageText>, WorkerFault> {
        let outlining = self.outliner.outline(vec![picture.clone()])?;
        let state = Mutex::new(LookState::Outlining(outlining));
        Ok(Submitted::forthcoming(PageLooking { looker: Arc::clone(self), picture, state }))
    }
}

impl PageLooking {
    fn begun(&self, outlined: Vec<Vec<OutlinedRegion>>) -> LookState {
        let Some(regions) = outlined.into_iter().next() else {
            return LookState::Done(Err(WorkerFault::Refused(PAGE_UNOUTLINED.to_owned())));
        };
        let cut = |(region, found): (usize, &OutlinedRegion)| {
            let crop = CropAsked { task: found.owed?, picture: self.picture.cropped(&found.corners)? };
            Some(CropOwed { region, crop })
        };
        let owed: VecDeque<CropOwed> = regions.iter().enumerate().filter_map(cut).take(MOST_PAGE_CROPS).collect();
        let (sent, texts) = (Vec::new(), BTreeMap::new());
        LookState::Reading(RegionsRead { regions, owed, sent, texts, end: PageEnd::Whole })
    }

    fn hand_out(&self, read: &mut RegionsRead) -> Result<(), WorkerFault> {
        while let Some(CropOwed { region, crop }) = read.owed.pop_front() {
            let pictured = crop.task == DecoderTask::Picture && self.looker.describer.is_some();
            match self.looker.decoder(crop.task).write(crop.clone()) {
                Ok(written) => read.sent.push(CropSent { region, pictured, written, crop }),
                Err(WorkerFault::Crowded | WorkerFault::NotNow(_)) => {
                    read.owed.push_front(CropOwed { region, crop });
                    return Ok(());
                }
                Err(WorkerFault::Refused(_)) => {}
                Err(fault) => return Err(fault),
            }
        }
        Ok(())
    }

    fn keep(&self, read: &mut RegionsRead, sent: &CropPlaced, written: PageText) {
        let PageText { text, end } = written;
        read.end = worse(read.end, end);
        let ruled = sent.pictured && !self.looker.lined;
        let kept = if ruled { described_text(&text) } else { text };
        read.texts.insert(sent.region, kept);
    }

    fn take(&self, read: &mut RegionsRead, patience: Duration) -> Result<(), WorkerFault> {
        if read.sent.is_empty() && !read.owed.is_empty() {
            nap(patience);
        }
        let mut waiting = Vec::new();
        let mut patient = patience;
        for sent in std::mem::take(&mut read.sent) {
            if !sent.written.arrived(patient) {
                waiting.push(sent);
                patient = Duration::ZERO;
                continue;
            }
            let CropSent { region, pictured, written, crop } = sent;
            let placed = CropPlaced { region, pictured };
            match written.finish() {
                Ok(text) => self.keep(read, &placed, text),
                Err(WorkerFault::Refused(_)) => {}
                Err(WorkerFault::Crowded | WorkerFault::NotNow(_)) => read.owed.push_back(CropOwed { region, crop }),
                Err(fault) => return Err(fault),
            }
        }
        read.sent = waiting;
        Ok(())
    }

    fn read_on(&self, mut read: RegionsRead, patience: Duration) -> LookState {
        let handed = self.hand_out(&mut read);
        let stepped = handed.and_then(|()| self.take(&mut read, patience)).and_then(|()| self.hand_out(&mut read));
        match stepped {
            Err(fault) => LookState::Done(Err(fault)),
            Ok(()) if read.owed.is_empty() && read.sent.is_empty() => LookState::Done(Ok(self.looker.joined(&read))),
            Ok(()) => LookState::Reading(read),
        }
    }

    fn advance(&self, patience: Duration) {
        let mut state = locked(&self.state);
        *state = match std::mem::replace(&mut *state, LookState::Done(Err(WorkerFault::Crowded))) {
            LookState::Outlining(outlining) if outlining.arrived(patience) => {
                outlining.finish().map_or_else(|fault| LookState::Done(Err(fault)), |outlined| self.begun(outlined))
            }
            LookState::Reading(read) => self.read_on(read, patience),
            waiting @ (LookState::Outlining(_) | LookState::Done(_)) => waiting,
        };
    }
}

impl Forthcoming<PageText> for PageLooking {
    fn arrived(&self, patience: Duration) -> bool {
        self.advance(patience);
        if matches!(&*locked(&self.state), LookState::Reading(_)) {
            self.advance(Duration::ZERO);
        }
        matches!(&*locked(&self.state), LookState::Done(_))
    }

    fn finish(self: Box<Self>) -> Result<PageText, WorkerFault> {
        loop {
            self.advance(sift_proto::worker::SIGN_EVERY);
            let mut state = locked(&self.state);
            if let LookState::Done(done) = &mut *state {
                return std::mem::replace(done, Err(WorkerFault::Crowded));
            }
        }
    }
}
