use std::io::Write;
use std::path::Path;

use sift_core::num::{at, wide};
use sift_core::time::{Clock, Deadline};
use sift_model::describing_package::DescribingPackage;
use sift_model::engines::ENGINE_PLAN;
use sift_model::layout_package::LayoutPackage;
use sift_model::lines_package::LinesPackage;
use sift_model::package::{Package, Trust};
use sift_model::reading_package::ReadingPackage;
use sift_model::rung::Rung;
use sift_proto::page::PIXEL_BYTES;
use sift_start::StartFault;
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::describer::describing_on_engines;
use crate::line_reader::{DETECTOR_PART, LinesReader, RECOGNISER_PART};
use crate::outlines::PageOutliner;
use crate::patches::Raster;
use crate::reader_engines::{ENGINE_PARTS, EnginePart};
use crate::regions::RegionReader;
use crate::session::outlining::{LAYOUT_PAGES, LAYOUT_PART};
use crate::session::{Breakdown, Runtime};
use crate::trial::{
    BATCH_RUNS, EngineTrying, SEATS_RUNS, SeatsAsked, TRIED_SHADE, TrialFault, UsualMemory, rows_run, seats_run,
};

const ENGINE_CONTEXT: &str = "context.onnx";

pub fn outline_run(mut outliner: PageOutliner, side: usize, pages: usize) -> impl FnMut() -> Result<u64, Breakdown> {
    let pixels = vec![TRIED_SHADE; side.saturating_mul(side).saturating_mul(at(PIXEL_BYTES))];
    move || {
        let page = Raster { height: side, width: side, pixels: &pixels };
        outliner.regions(&vec![page; pages]).map(|found| wide(found.len()))
    }
}

pub fn lines_run(mut reader: LinesReader) -> impl FnMut() -> Result<u64, Breakdown> {
    move || reader.reread().map(|read| wide(read.lines.len()))
}

pub struct PackageTrial<'a> {
    pub runtime: &'a Runtime,
    pub files: &'a dyn Files,
    pub clock: &'a dyn Clock,
    pub free: &'a dyn Fn() -> Result<u64, StartFault>,
    pub package: &'a Path,
    pub engine: &'a Path,
    pub opening: Deadline,
}

impl PackageTrial<'_> {
    pub fn note(&self, shown: &mut dyn Write) -> Result<(), TrialFault> {
        let (files, folder, opening) = (self.files, self.package, self.opening);
        if ReadingPackage::is_one(files, folder, opening)? {
            return self.note_reader(&ReadingPackage::open(files, folder, Trust::Contents, opening)?, shown);
        }
        if DescribingPackage::is_one(files, folder, opening)? {
            return self.note_describer(&DescribingPackage::open(files, folder, Trust::Contents, opening)?, shown);
        }
        if LayoutPackage::is_one(files, folder, opening)? {
            return self.note_layout(&LayoutPackage::open(files, folder, Trust::Contents, opening)?, shown);
        }
        if LinesPackage::is_one(files, folder, opening)? {
            return self.note_lines(&LinesPackage::open(files, folder, Trust::Contents, opening)?, shown);
        }
        self.note_rows(&Package::open(files, folder, Trust::Contents, opening)?, shown)
    }

    fn note_layout(&self, package: &LayoutPackage, shown: &mut dyn Write) -> Result<(), TrialFault> {
        let side = at(package.recipe().side);
        let pages = at(LAYOUT_PAGES);
        let open = || Ok(outline_run(PageOutliner::on_engine(self.runtime, package, self.engine)?, side, pages));
        self.trying(self.plans(&[LAYOUT_PART])?, BATCH_RUNS).note(self.engine, open, shown)
    }

    fn note_lines(&self, package: &LinesPackage, shown: &mut dyn Write) -> Result<(), TrialFault> {
        let open = || Ok(lines_run(LinesReader::on_engines(self.runtime, package, self.engine)?));
        let parts = [DETECTOR_PART, RECOGNISER_PART];
        self.trying(self.plans(&parts)?, BATCH_RUNS).note(self.engine, open, shown)
    }

    fn note_reader(&self, package: &ReadingPackage, shown: &mut dyn Write) -> Result<(), TrialFault> {
        let asked = SeatsAsked::of_reader(package.recipe());
        let open = || Ok(seats_run(RegionReader::on_engines(self.runtime, package, self.engine)?, asked));
        self.trying(self.plans(&ENGINE_PARTS.map(EnginePart::folder))?, SEATS_RUNS).note(self.engine, open, shown)
    }

    fn note_describer(&self, package: &DescribingPackage, shown: &mut dyn Write) -> Result<(), TrialFault> {
        let asked = SeatsAsked::of_describer(package.recipe());
        let open = || Ok(seats_run(describing_on_engines(self.runtime, package, self.engine)?, asked));
        self.trying(self.plans(&ENGINE_PARTS.map(EnginePart::folder))?, SEATS_RUNS).note(self.engine, open, shown)
    }

    fn note_rows(&self, package: &Package, shown: &mut dyn Write) -> Result<(), TrialFault> {
        let context = self.engine.join(ENGINE_CONTEXT);
        let needs = Rung::beside(self.files, &context, self.opening)?.needs(package.formula().kind);
        let open = || Ok(rows_run(self.runtime.engine(package, &context)?, package.formula()));
        self.trying(UsualMemory::About(needs), BATCH_RUNS).note(self.engine, open, shown)
    }

    const fn trying(&self, usual: UsualMemory, runs: u32) -> EngineTrying<'_> {
        EngineTrying { files: self.files, clock: self.clock, free: self.free, usual, runs }
    }

    fn plans(&self, parts: &[&str]) -> Result<UsualMemory, TrialFault> {
        let length = |part: &&str| self.files.length(&self.engine.join(part).join(ENGINE_PLAN));
        let lengths = parts.iter().map(length).collect::<Result<Vec<u64>, Failure>>();
        Ok(UsualMemory::AtLeast(lengths.map_err(TrialFault::Lacking)?.into_iter().fold(0, u64::saturating_add)))
    }
}
