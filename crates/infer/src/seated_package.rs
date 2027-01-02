use std::path::Path;

use sift_model::describing_package::DescribingPackage;
use sift_model::package::Device;
use sift_model::reading_package::{ReaderPieces, ReadingPackage, ReadingReference};

use crate::batching::ReaderBatching;
use crate::describer::{describing_on_engines, describing_parts, describing_reader};
use crate::part_shapes::ReaderGraphs;
use crate::reader_engines::{DESCRIBING_RUNGS, READING_RUNGS, ReaderBoxes};
use crate::regions::{RegionReader, SeatedParts, reading_parts};
use crate::session::{Breakdown, Runtime};

#[derive(Clone, Copy)]
pub enum SeatedPackage<'a> {
    Reading(&'a ReadingPackage),
    Describing(&'a DescribingPackage),
}

impl SeatedPackage<'_> {
    pub(crate) fn pieces(&self) -> ReaderPieces {
        match self {
            Self::Reading(package) => package.files(Device::Gpu),
            Self::Describing(package) => package.files(Device::Gpu),
        }
    }

    pub(crate) fn graphs(&self) -> ReaderGraphs {
        match self {
            Self::Reading(package) => ReaderGraphs::reading(package.recipe()),
            Self::Describing(package) => ReaderGraphs::describing(package.recipe()),
        }
    }

    pub(crate) const fn rungs(&self) -> &'static [u32] {
        match self {
            Self::Reading(_) => &READING_RUNGS,
            Self::Describing(_) => &DESCRIBING_RUNGS,
        }
    }

    pub(crate) fn boxes(&self, prompt_rows: u32) -> ReaderBoxes {
        match self {
            Self::Reading(package) => ReaderBoxes::of(package.recipe(), prompt_rows),
            Self::Describing(package) => ReaderBoxes::describing(package.recipe(), prompt_rows),
        }
    }

    pub(crate) fn on_engines(&self, runtime: &Runtime, rung: &Path) -> Result<RegionReader, Breakdown> {
        match self {
            Self::Reading(package) => RegionReader::on_engines(runtime, package, rung),
            Self::Describing(package) => describing_on_engines(runtime, package, rung),
        }
    }

    pub(crate) fn on_processor(&self, runtime: &Runtime, room: usize) -> Result<RegionReader, Breakdown> {
        let batching = ReaderBatching::whole(room);
        match self {
            Self::Reading(package) => RegionReader::of(runtime, package, Device::Cpu, batching),
            Self::Describing(package) => describing_reader(runtime, package, Device::Cpu, batching),
        }
    }

    pub(crate) const fn reference(&self) -> &ReadingReference {
        match self {
            Self::Reading(package) => package.reference(),
            Self::Describing(package) => package.reference(),
        }
    }

    pub(crate) fn parts(&self, batching: ReaderBatching) -> Result<SeatedParts, Breakdown> {
        match self {
            Self::Reading(package) => reading_parts(package, batching),
            Self::Describing(package) => describing_parts(package, batching),
        }
    }
}
