use std::path::Path;

use sift_core::hash::ContentHash;
use sift_core::num::thin;
use sift_model::describing_package::DescribingPackage;
use sift_model::describing_recipe::DescribingRecipe;
use sift_model::package::{Device as PackageDevice, Trust};
use sift_model::published_describer::PublishedDescriber;
use sift_model::reading_package::ReadingReference;
use sift_model::unfit::Unfit;

use crate::describer::PictureDescriber;
use crate::pack::PackFault;
use crate::pack::drawing::{PartsPlaced, PartsPlan, PartsSource};
use crate::pack::kinds::PackageKind;
use crate::pack::reading::tower::tower_written;
use crate::pack::reading::{DESCRIBER_MANNER, DecoderPlan};
use crate::session::Runtime;

const DESCRIBER_MOST_WORDS: u32 = 2048;

pub(crate) struct DescriberMaking<'a> {
    pub(crate) source: PartsSource<'a>,
    pub(crate) published: &'a PublishedDescriber,
}

impl DescriberMaking<'_> {
    fn opened(&self, folder: &Path, trust: Trust<'_>) -> Result<DescribingPackage, PackFault> {
        Ok(DescribingPackage::open(self.source.files, folder, trust, self.source.deadline)?)
    }
}

impl PackageKind for DescriberMaking<'_> {
    fn place(&self, folder: &Path) -> Result<(), PackFault> {
        let shape = &self.published.shape;
        let seeing = |precision| tower_written(shape, &self.source.layout, precision);
        let decoder = DecoderPlan { shape: &shape.decoder, manner: &DESCRIBER_MANNER };
        let plan = PartsPlan { decoder, seeing: &seeing };
        let PartsPlaced { names: files, vocabulary } = self.source.place(folder, &self.published.tokenizer, &plan)?;
        let recipe = DescribingRecipe {
            vocabulary,
            most_words: DESCRIBER_MOST_WORDS,
            layers: thin(shape.decoder.layers),
            hidden: thin(shape.decoder.hidden),
            kv_heads: thin(shape.decoder.kv_heads),
            head_dim: thin(shape.decoder.head_dim),
            patch: thin(shape.tower.patch),
            merge: thin(shape.tower.merge),
            longest: thin(shape.tower.longest),
            files,
        };
        let unread = ReadingReference { height: 1, width: 1, words: Vec::new(), sure: Vec::new() };
        self.source.state(folder, &recipe.text(), &unread)
    }

    fn reread(&self, folder: &Path, runtime: &Runtime) -> Result<String, PackFault> {
        let package = self.opened(folder, Trust::Name)?;
        Ok(PictureDescriber::of(runtime, &package, PackageDevice::Cpu)?.reread()?.text())
    }

    fn prove(&self, named: &Path, runtime: &Runtime) -> Result<(), PackFault> {
        let package = self.opened(named, Trust::Contents)?;
        PictureDescriber::of(runtime, &package, PackageDevice::Cpu)?.checked(package.reference())?;
        Ok(())
    }

    fn identity(&self, folder: &Path) -> Result<ContentHash, Unfit> {
        DescribingPackage::identity(self.source.files, folder, self.source.deadline)
    }

    fn listed(&self, folder: &Path) -> Result<Vec<String>, PackFault> {
        Ok(self.opened(folder, Trust::Name)?.recipe().listed().into_iter().map(str::to_owned).collect())
    }
}
