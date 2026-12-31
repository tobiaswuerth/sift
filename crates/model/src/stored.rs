use std::path::Path;

use sift_core::hash::ContentHash;
use sift_core::time::Deadline;
use sift_proto::worker::ModelKind;
use sift_store::files::Files;

use crate::describing_package::DescribingPackage;
use crate::describing_recipe::DESCRIBING_KIND;
use crate::formula::Purpose;
use crate::layout_package::LayoutPackage;
use crate::layout_recipe::LAYOUT_KIND;
use crate::lines_package::LinesPackage;
use crate::lines_recipe::LINES_KIND;
use crate::package::{Package, Trust, kind_stated, listed, named_as};
use crate::reading_package::ReadingPackage;
use crate::reading_recipe::READING_KIND;
use crate::unfit::Unfit;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredPackage {
    pub name: ContentHash,
    pub kind: ModelKind,
    pub files: Vec<String>,
}

#[must_use]
pub const fn kind_word(kind: ModelKind) -> &'static str {
    match kind {
        ModelKind::Embedding => Purpose::Embedding.word(),
        ModelKind::Ranking => Purpose::Ranking.word(),
        ModelKind::Reading => READING_KIND,
        ModelKind::Layout => LAYOUT_KIND,
        ModelKind::Lines => LINES_KIND,
        ModelKind::Describing => DESCRIBING_KIND,
    }
}

impl From<Purpose> for ModelKind {
    fn from(purpose: Purpose) -> Self {
        match purpose {
            Purpose::Embedding => Self::Embedding,
            Purpose::Ranking => Self::Ranking,
        }
    }
}

impl StoredPackage {
    fn of(name: ContentHash, kind: ModelKind, listed: &[&str]) -> Self {
        Self { name, kind, files: listed.iter().map(|file| (*file).to_owned()).collect() }
    }

    pub fn open(files: &dyn Files, folder: &Path, trust: Trust<'_>, deadline: Deadline) -> Result<Self, Unfit> {
        named_as(files, folder)?;
        Ok(match kind_stated(files, folder, deadline)?.as_str() {
            READING_KIND => {
                let package = ReadingPackage::open(files, folder, trust, deadline)?;
                Self::of(package.name(), ModelKind::Reading, &package.recipe().listed())
            }
            LAYOUT_KIND => {
                let package = LayoutPackage::open(files, folder, trust, deadline)?;
                Self::of(package.name(), ModelKind::Layout, &package.recipe().listed())
            }
            LINES_KIND => {
                let package = LinesPackage::open(files, folder, trust, deadline)?;
                Self::of(package.name(), ModelKind::Lines, &package.recipe().listed())
            }
            DESCRIBING_KIND => {
                let package = DescribingPackage::open(files, folder, trust, deadline)?;
                Self::of(package.name(), ModelKind::Describing, &package.recipe().listed())
            }
            _ => {
                let package = Package::open(files, folder, trust, deadline)?;
                Self::of(package.name(), package.formula().kind.into(), &listed(package.formula()))
            }
        })
    }
}
