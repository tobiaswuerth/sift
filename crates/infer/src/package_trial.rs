use std::io::Write;
use std::path::Path;

use sift_core::time::{Clock, Deadline};
use sift_model::describing_package::DescribingPackage;
use sift_model::package::{Package, Trust};
use sift_model::reading_package::ReadingPackage;
use sift_model::rung::Rung;
use sift_start::StartFault;
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::describer::describing_on_engines;
use crate::reader_engines::{ENGINE_PARTS, EnginePart};
use crate::regions::RegionReader;
use crate::session::Runtime;
use crate::trial::{BATCH_RUNS, EngineTrying, SEATS_RUNS, SeatsAsked, TrialFault, UsualMemory, rows_run, seats_run};

const ENGINE_CONTEXT: &str = "context.onnx";
const ENGINE_PLAN: &str = "engine.plan";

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
        self.note_rows(&Package::open(files, folder, Trust::Contents, opening)?, shown)
    }

    fn note_reader(&self, package: &ReadingPackage, shown: &mut dyn Write) -> Result<(), TrialFault> {
        let asked = SeatsAsked::of_reader(package.recipe());
        let open = || Ok(seats_run(RegionReader::on_engines(self.runtime, package, self.engine)?, asked));
        self.trying(self.plans()?, SEATS_RUNS).note(self.engine, open, shown)
    }

    fn note_describer(&self, package: &DescribingPackage, shown: &mut dyn Write) -> Result<(), TrialFault> {
        let asked = SeatsAsked::of_describer(package.recipe());
        let open = || Ok(seats_run(describing_on_engines(self.runtime, package, self.engine)?, asked));
        self.trying(self.plans()?, SEATS_RUNS).note(self.engine, open, shown)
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

    fn plans(&self) -> Result<UsualMemory, TrialFault> {
        let length = |part: &EnginePart| self.files.length(&self.engine.join(part.folder()).join(ENGINE_PLAN));
        let lengths = ENGINE_PARTS.iter().map(length).collect::<Result<Vec<u64>, Failure>>();
        Ok(UsualMemory::AtLeast(lengths.map_err(TrialFault::Lacking)?.into_iter().fold(0, u64::saturating_add)))
    }
}
