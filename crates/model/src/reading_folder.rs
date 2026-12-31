use std::fmt;
use std::path::{Path, PathBuf};

use sift_core::hash::{ContentHash, Hashing};
use sift_core::time::Deadline;
use sift_proto::worker::ModelKind;
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::checks::named;
use crate::describing_recipe::DESCRIBING_KIND;
use crate::formula::RECIPE_FILE;
use crate::layout_recipe::LAYOUT_KIND;
use crate::lines_recipe::LINES_KIND;
use crate::package::{Trust, kind_stated, of_file};
use crate::reading_recipe::READING_KIND;
use crate::stored::StoredPackage;
use crate::unfit::Unfit;

const ONE_ITSELF: &str = "is one package itself";
const GONE_OR_BARE: &str = "is gone or holds nothing (a drive that is not connected can leave it so)";

#[derive(Clone, Debug, PartialEq, Eq)]
struct PartPlaced {
    name: ContentHash,
    folder: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadingFolder {
    weights: ContentHash,
    reader: PartPlaced,
    layout: PartPlaced,
    lines: Option<PartPlaced>,
    describer: Option<PartPlaced>,
}

#[must_use]
pub fn joined_names(names: &[ContentHash]) -> ContentHash {
    let mut hashing = Hashing::default();
    for name in names {
        hashing.add(name.bytes());
    }
    hashing.done()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadingPart<'a> {
    pub kind: ModelKind,
    pub name: ContentHash,
    pub folder: &'a Path,
}

struct PackageLying {
    name: String,
    kind: String,
}

enum PartAmiss<'a> {
    Lacking(&'a str),
    Doubled { kind: &'a str, one: &'a str, other: &'a str },
}

impl fmt::Display for PartAmiss<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Lacking(kind) => write!(formatter, "lacks a {kind} package"),
            Self::Doubled { kind, one, other } => {
                write!(formatter, "holds two {kind} packages, `{one}` and `{other}`")
            }
        }
    }
}

fn lying(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<Vec<PackageLying>, Unfit> {
    let mut found = Vec::new();
    for name in files.list(folder)? {
        match kind_stated(files, &folder.join(&name), deadline) {
            Ok(kind) => found.push(PackageLying { name, kind }),
            Err(unfit) if stray(&name, &unfit) => {}
            Err(unfit) => return placed(&name, Err(unfit)),
        }
    }
    Ok(found)
}

fn sole<'a>(lying: &'a [PackageLying], kind: &'a str) -> Result<&'a str, PartAmiss<'a>> {
    let mut found = lying.iter().filter(|package| package.kind == kind).map(|package| package.name.as_str());
    match (found.next(), found.next()) {
        (Some(one), None) => Ok(one),
        (Some(one), Some(other)) => Err(PartAmiss::Doubled { kind, one, other }),
        (None, _) => Err(PartAmiss::Lacking(kind)),
    }
}

fn sole_if_any<'a>(lying: &'a [PackageLying], kind: &'a str) -> Result<Option<&'a str>, PartAmiss<'a>> {
    match sole(lying, kind) {
        Ok(found) => Ok(Some(found)),
        Err(PartAmiss::Lacking(_)) => Ok(None),
        Err(amiss @ PartAmiss::Doubled { .. }) => Err(amiss),
    }
}

fn stray(name: &str, unfit: &Unfit) -> bool {
    matches!(unfit, Unfit::Unreadable(Failure::Missing(_))) || ContentHash::parsed(name).is_none()
}

fn placed<T>(name: &str, read: Result<T, Unfit>) -> Result<T, Unfit> {
    read.map_err(|unfit| {
        let Unfit::Part { file, .. } = &unfit else { return unfit };
        of_file(&format!("{name}/{file}"), unfit)
    })
}

impl PartPlaced {
    fn at(folder: &Path, name: &str) -> Result<Self, Unfit> {
        let folder = folder.join(name);
        Ok(Self { name: placed(name, named(&folder))?, folder })
    }

    fn part(&self, kind: ModelKind) -> ReadingPart<'_> {
        ReadingPart { kind, name: self.name, folder: &self.folder }
    }
}

impl ReadingFolder {
    pub fn lying(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<Self, Unfit> {
        let unwhole = |what: String| Unfit::Unwhole { folder: folder.to_owned(), what };
        let lying = lying(files, folder, deadline)?;
        if files.list(folder)?.is_empty() {
            return Err(unwhole(GONE_OR_BARE.to_owned()));
        }
        let (reader, layout) = match (sole(&lying, READING_KIND), sole(&lying, LAYOUT_KIND)) {
            (Ok(reader), Ok(layout)) => (reader, layout),
            _ if files.length(&folder.join(RECIPE_FILE)).is_ok() => return Err(unwhole(ONE_ITSELF.to_owned())),
            (Err(one), Err(other)) => return Err(unwhole(format!("{one} and {other}"))),
            (Err(amiss), Ok(_)) | (Ok(_), Err(amiss)) => return Err(unwhole(amiss.to_string())),
        };
        let beside = |kind| {
            let found = sole_if_any(&lying, kind).map_err(|amiss| unwhole(amiss.to_string()))?;
            found.map(|name| PartPlaced::at(folder, name)).transpose()
        };
        let (reader, layout) = (PartPlaced::at(folder, reader)?, PartPlaced::at(folder, layout)?);
        let (lines, describer) = (beside(LINES_KIND)?, beside(DESCRIBING_KIND)?);
        let parts = [Some(&reader), Some(&layout), lines.as_ref(), describer.as_ref()];
        let names: Vec<ContentHash> = parts.into_iter().flatten().map(|part| part.name).collect();
        Ok(Self { weights: joined_names(&names), reader, layout, lines, describer })
    }

    pub fn open(files: &dyn Files, folder: &Path, trust: Trust<'_>, deadline: Deadline) -> Result<Self, Unfit> {
        let found = Self::lying(files, folder, deadline)?;
        for part in found.parts() {
            placed(&part.name.to_string(), StoredPackage::open(files, part.folder, trust, deadline))?;
        }
        Ok(found)
    }

    #[must_use]
    pub const fn name(&self) -> ContentHash {
        self.reader.name
    }

    #[must_use]
    pub const fn layout_name(&self) -> ContentHash {
        self.layout.name
    }

    #[must_use]
    pub const fn weights(&self) -> ContentHash {
        self.weights
    }

    #[must_use]
    pub fn reader(&self) -> &Path {
        &self.reader.folder
    }

    #[must_use]
    pub fn layout(&self) -> &Path {
        &self.layout.folder
    }

    #[must_use]
    pub fn parts(&self) -> Vec<ReadingPart<'_>> {
        let needed = [self.reader.part(ModelKind::Reading), self.layout.part(ModelKind::Layout)];
        let lines = self.lines.as_ref().map(|part| part.part(ModelKind::Lines));
        let describer = self.describer.as_ref().map(|part| part.part(ModelKind::Describing));
        needed.into_iter().chain(lines).chain(describer).collect()
    }

    #[must_use]
    pub fn lines(&self) -> Option<&Path> {
        self.lines.as_ref().map(|part| part.folder.as_path())
    }

    #[must_use]
    pub fn describer(&self) -> Option<&Path> {
        self.describer.as_ref().map(|part| part.folder.as_path())
    }
}
