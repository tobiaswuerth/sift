use std::path::Path;

use sift_core::hash::ContentHash;
use sift_model::package::{Device as PackageDevice, Trust};
use sift_model::published_reader::PublishedReader;
use sift_model::reading_package::{ReadingPackage, ReadingReference};
use sift_model::reading_recipe::ReadingRecipe;
use sift_model::unfit::Unfit;

use crate::batching::ReaderBatching;
use crate::pack::PackFault;
use crate::pack::drawing::{PartsPlaced, PartsPlan, PartsSource};
use crate::pack::kinds::PackageKind;
use crate::pack::reading::{DecoderPlan, READER_MANNER, sight};
use crate::regions::RegionReader;
use crate::session::Runtime;

const READER_MOST_WORDS: u32 = 4096;
const REFERENCE_HEIGHT: u32 = 48;
const REFERENCE_WIDTH: u32 = 160;
const REFERENCE_ROOM: usize = 8;

pub(crate) struct ReaderMaking<'a> {
    pub(crate) source: PartsSource<'a>,
    pub(crate) published: &'a PublishedReader,
}

impl PackageKind for ReaderMaking<'_> {
    fn place(&self, folder: &Path) -> Result<(), PackFault> {
        let seeing = |precision| sight::written(&self.published.shape, &self.source.layout, precision);
        let decoder = DecoderPlan { shape: &self.published.shape.decoder(), manner: &READER_MANNER };
        let plan = PartsPlan { decoder, seeing: &seeing };
        let PartsPlaced { names, vocabulary } = self.source.place(folder, &self.published.tokenizer, &plan)?;
        let shape = &self.published.shape;
        let thin = |value: usize| u32::try_from(value).unwrap_or(u32::MAX);
        let recipe = ReadingRecipe {
            vocabulary,
            most_words: READER_MOST_WORDS,
            layers: thin(shape.layers),
            hidden: thin(shape.hidden),
            kv_heads: thin(shape.kv_heads),
            head_dim: thin(shape.head_dim),
            patch: thin(shape.sight.patch),
            merge: thin(shape.sight.merge),
            side: thin(shape.sight.side),
            least_pixels: thin(shape.sight.least_pixels),
            most_pixels: thin(shape.sight.most_pixels),
            files: names,
        };
        let (height, width) = (REFERENCE_HEIGHT, REFERENCE_WIDTH);
        let unread = ReadingReference { height, width, words: Vec::new(), sure: Vec::new() };
        self.source.state(folder, &recipe.text(), &unread)
    }

    fn reread(&self, folder: &Path, runtime: &Runtime) -> Result<String, PackFault> {
        let package = ReadingPackage::open(self.source.files, folder, Trust::Name, self.source.deadline)?;
        let batching = ReaderBatching::whole(REFERENCE_ROOM);
        let mut reader = RegionReader::of(runtime, &package, PackageDevice::Cpu, batching)?;
        Ok(reader.reread(package.reference())?.text())
    }

    fn prove(&self, named: &Path, runtime: &Runtime) -> Result<(), PackFault> {
        let package = ReadingPackage::open(self.source.files, named, Trust::Contents, self.source.deadline)?;
        let batching = ReaderBatching::whole(REFERENCE_ROOM);
        RegionReader::of(runtime, &package, PackageDevice::Cpu, batching)?.checked(package.reference())?;
        Ok(())
    }

    fn identity(&self, folder: &Path) -> Result<ContentHash, Unfit> {
        ReadingPackage::identity(self.source.files, folder, self.source.deadline)
    }

    fn listed(&self, folder: &Path) -> Result<Vec<String>, PackFault> {
        let package = ReadingPackage::open(self.source.files, folder, Trust::Name, self.source.deadline)?;
        Ok(package.recipe().listed().into_iter().map(str::to_owned).collect())
    }
}
