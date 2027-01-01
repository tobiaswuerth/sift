use std::collections::VecDeque;

use sift_proto::calls::OutlinedRegion;
use sift_proto::page::Picture;

use crate::line_reader::LinesReader;
use crate::lined_page::lined_regions;
use crate::lines::looks::{LinesCut, LinesLook, LinesSheet};
use crate::outlines::{PageOutliner, PageSquare};
use crate::page_regions::PageRegion;
use crate::patches::raster;
use crate::session::Breakdown;
use crate::session::lining::SpotsFound;
use crate::work::outline::{lined, unlined};

const ONE_HAND: usize = 1;

pub struct PageGiven {
    pub call: u64,
    pub picture: Picture,
    pub lines: Option<u32>,
}

pub enum PageJob {
    Lay { page: PageGiven, side: usize },
    Look { page: PageSpotted, spots: SpotsFound },
}

pub struct PageLaid {
    call: u64,
    lines: Option<u32>,
    square: PageSquare,
    sheet: Option<LinesSheet>,
}

pub struct PageSpotted {
    call: u64,
    lines: Option<u32>,
    regions: Vec<PageRegion>,
    sheet: LinesSheet,
    micros: u64,
}

pub struct PageCut {
    call: u64,
    lines: Option<u32>,
    regions: Vec<PageRegion>,
    cut: LinesCut,
    micros: u64,
}

pub enum PageMade {
    Laid(PageLaid),
    Closer(PageSpotted),
    Cut(PageCut),
}

pub struct PageOutlined {
    pub call: u64,
    pub regions: Vec<OutlinedRegion>,
    pub micros: u64,
}

#[derive(Default)]
pub struct PagesTurned {
    pub outlined: Vec<PageOutlined>,
    pub jobs: Vec<PageJob>,
    pub lineless: Vec<u64>,
}

pub struct PageDesk {
    outliner: PageOutliner,
    labels: Vec<String>,
    laid: VecDeque<PageLaid>,
    closer: VecDeque<PageSpotted>,
    cut: VecDeque<PageCut>,
}

fn lay(page: &PageGiven, side: usize) -> Result<PageLaid, Breakdown> {
    let PageGiven { call, picture, lines } = page;
    let raster = raster(picture);
    let sheet = lines.map(|_| LinesSheet::of(&raster, ONE_HAND)).transpose()?;
    Ok(PageLaid { call: *call, lines: *lines, square: PageSquare::of(&raster, side, ONE_HAND)?, sheet })
}

impl PageJob {
    #[must_use]
    pub const fn call(&self) -> u64 {
        match self {
            Self::Lay { page, .. } => page.call,
            Self::Look { page, .. } => page.call,
        }
    }

    pub const fn charge(&mut self, micros: u64) {
        if let Self::Look { page, .. } = self {
            page.micros = page.micros.saturating_add(micros);
        }
    }

    pub fn done(self) -> Result<PageMade, Breakdown> {
        let (PageSpotted { call, lines, regions, sheet, micros }, spots) = match self {
            Self::Lay { page, side } => return lay(&page, side).map(PageMade::Laid),
            Self::Look { page, spots } => (page, spots),
        };
        Ok(match sheet.seen(&spots, ONE_HAND)? {
            LinesLook::Closer(sheet) => PageMade::Closer(PageSpotted { call, lines, regions, sheet, micros }),
            LinesLook::Cut(cut) => PageMade::Cut(PageCut { call, lines, regions, cut, micros }),
        })
    }
}

impl PagesTurned {
    fn look(&mut self, page: PageSpotted, reader: &mut LinesReader) -> Result<(), Breakdown> {
        let spots = reader.spots(&page.sheet)?;
        self.jobs.push(PageJob::Look { page, spots });
        Ok(())
    }
}

impl PageDesk {
    #[must_use]
    pub const fn new(outliner: PageOutliner, labels: Vec<String>) -> Self {
        Self { outliner, labels, laid: VecDeque::new(), closer: VecDeque::new(), cut: VecDeque::new() }
    }

    #[must_use]
    pub fn asked(&self, page: PageGiven) -> PageJob {
        PageJob::Lay { page, side: self.outliner.side() }
    }

    pub fn take(&mut self, made: PageMade) {
        match made {
            PageMade::Laid(page) => self.laid.push_back(page),
            PageMade::Closer(page) => self.closer.push_back(page),
            PageMade::Cut(page) => self.cut.push_back(page),
        }
    }

    #[must_use]
    pub fn held(&self) -> Vec<u64> {
        let laid = self.laid.iter().map(|page| page.call);
        let closer = self.closer.iter().map(|page| page.call);
        laid.chain(closer).chain(self.cut.iter().map(|page| page.call)).collect()
    }

    #[must_use]
    pub fn waits(&self) -> bool {
        !(self.laid.is_empty() && self.closer.is_empty() && self.cut.is_empty())
    }

    #[must_use]
    pub fn lines_wanted(&self) -> Option<u32> {
        let ahead = self.cut.front().map(|page| page.lines).or_else(|| self.closer.front().map(|page| page.lines));
        ahead.or_else(|| self.laid.front().map(|page| page.lines)).flatten()
    }

    pub fn turn(&mut self, reader: Option<&mut LinesReader>) -> Result<PagesTurned, Breakdown> {
        let mut turned = PagesTurned::default();
        if let Some(page) = self.cut.pop_front() {
            self.read(page, reader, &mut turned)?;
        } else if let Some(page) = self.closer.pop_front() {
            match reader {
                Some(reader) => turned.look(page, reader)?,
                None => turned.lineless.push(page.call),
            }
        } else if let Some(page) = self.laid.pop_front() {
            self.outline(page, reader, &mut turned)?;
        }
        Ok(turned)
    }

    fn read(&self, page: PageCut, reader: Option<&mut LinesReader>, turned: &mut PagesTurned) -> Result<(), Breakdown> {
        let PageCut { call, regions, cut, micros, .. } = page;
        let Some(reader) = reader else {
            turned.lineless.push(call);
            return Ok(());
        };
        let read = reader.read(cut)?;
        let regions = lined(lined_regions(&read, regions, &self.labels), &self.labels);
        turned.outlined.push(PageOutlined { call, regions, micros });
        Ok(())
    }

    fn outline(
        &mut self,
        page: PageLaid,
        reader: Option<&mut LinesReader>,
        turned: &mut PagesTurned,
    ) -> Result<(), Breakdown> {
        let PageLaid { call, lines, square, sheet } = page;
        let regions = self.outliner.regions(&square)?;
        match (sheet, reader) {
            (Some(sheet), Some(reader)) => {
                turned.look(PageSpotted { call, lines, regions, sheet, micros: 0 }, reader)?;
            }
            (Some(_), None) => turned.lineless.push(call),
            (None, _) => {
                let regions = unlined(&regions, &self.labels);
                turned.outlined.push(PageOutlined { call, regions, micros: 0 });
            }
        }
        Ok(())
    }
}
