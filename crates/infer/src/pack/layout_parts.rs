use std::path::Path;

use sift_core::hash::ContentHash;
use sift_core::time::Deadline;
use sift_model::layout_package::{LayoutPackage, LayoutReference};
use sift_model::layout_recipe::{LayoutNames, LayoutParts, LayoutRecipe};
use sift_model::package::{Device as PackageDevice, Trust};
use sift_model::published_layout::PublishedLayout;
use sift_model::unfit::Unfit;
use sift_model::weights::Layout;
use sift_store::files::Files;

use crate::outlines::PageOutliner;
use crate::pack::PackFault;
use crate::pack::kinds::{KIND_REFERENCE, PackageKind};
use crate::pack::layout::written;
use crate::pack::package::PACK_RECIPE;
use crate::pack::precision::Precision;
use crate::pack::weights::WeightWriter;
use crate::session::Runtime;

fn parts(folder: &str) -> LayoutParts {
    LayoutParts { graph: format!("{folder}/layout.onnx"), weights: format!("{folder}/weights.safetensors") }
}

pub(crate) struct LayoutMaking<'a> {
    pub(crate) files: &'a dyn Files,
    pub(crate) deadline: Deadline,
    pub(crate) published: &'a PublishedLayout,
    pub(crate) layout: &'a Layout,
}

impl LayoutMaking<'_> {
    fn draw(&self, folder: &Path, names: &LayoutParts, precision: Precision) -> Result<(), PackFault> {
        let built = written(&self.published.shape, self.layout, precision)?;
        self.files.write(&folder.join(&names.graph), &built.graph)?;
        let source = self.published.weights();
        let writer = WeightWriter::new(self.files, self.deadline, &source);
        writer.store(&built.layout, &built.weights, &folder.join(&names.weights))
    }
}

impl PackageKind for LayoutMaking<'_> {
    fn place(&self, folder: &Path) -> Result<(), PackFault> {
        let names =
            LayoutNames { reference: KIND_REFERENCE.to_owned(), gpu: parts("graphs.gpu"), cpu: parts("graphs.cpu") };
        self.draw(folder, &names.cpu, Precision::Single)?;
        self.draw(folder, &names.gpu, Precision::Half)?;
        let shape = &self.published.shape;
        let thin = |value: usize| u32::try_from(value).unwrap_or(u32::MAX);
        let recipe = LayoutRecipe {
            side: thin(shape.side),
            queries: thin(shape.queries),
            labels: shape.labels.clone(),
            files: names,
        };
        let unread = LayoutReference { found: Vec::new() };
        self.files.write(&folder.join(KIND_REFERENCE), unread.text().as_bytes())?;
        Ok(self.files.write(&folder.join(PACK_RECIPE), recipe.text().as_bytes())?)
    }

    fn reread(&self, folder: &Path, runtime: &Runtime) -> Result<String, PackFault> {
        let package = LayoutPackage::open(self.files, folder, Trust::Name, self.deadline)?;
        Ok(PageOutliner::of(runtime, &package, PackageDevice::Cpu)?.reread()?.text())
    }

    fn prove(&self, named: &Path, runtime: &Runtime) -> Result<(), PackFault> {
        let package = LayoutPackage::open(self.files, named, Trust::Contents, self.deadline)?;
        PageOutliner::of(runtime, &package, PackageDevice::Cpu)?.checked(package.reference())?;
        Ok(())
    }

    fn identity(&self, folder: &Path) -> Result<ContentHash, Unfit> {
        LayoutPackage::identity(self.files, folder, self.deadline)
    }

    fn listed(&self, folder: &Path) -> Result<Vec<String>, PackFault> {
        let package = LayoutPackage::open(self.files, folder, Trust::Name, self.deadline)?;
        Ok(package.recipe().listed().into_iter().map(str::to_owned).collect())
    }
}
