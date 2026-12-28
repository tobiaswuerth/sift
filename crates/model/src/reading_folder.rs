use std::fmt;
use std::path::{Path, PathBuf};

use sift_core::hash::{ContentHash, Hashing};
use sift_core::time::Deadline;
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::describing_package::DescribingPackage;
use crate::describing_recipe::DESCRIBING_KIND;
use crate::formula::RECIPE_FILE;
use crate::layout_package::LayoutPackage;
use crate::layout_recipe::LAYOUT_KIND;
use crate::lines_package::LinesPackage;
use crate::lines_recipe::LINES_KIND;
use crate::package::{Trust, kind_stated, of_file};
use crate::reading_package::ReadingPackage;
use crate::reading_recipe::READING_KIND;
use crate::unfit::Unfit;

const ONE_ITSELF: &str = "is one package itself";
const GONE_OR_BARE: &str = "is gone or holds nothing (a drive that is not connected can leave it so)";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadingFolder {
    name: ContentHash,
    weights: ContentHash,
    reader: PathBuf,
    layout: PathBuf,
    lines: Option<PathBuf>,
    describer: Option<PathBuf>,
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
    pub kind: &'static str,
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

impl ReadingFolder {
    pub fn open(files: &dyn Files, folder: &Path, trust: Trust<'_>, deadline: Deadline) -> Result<Self, Unfit> {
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
        let [reads, lays] = [reader, layout].map(|name| folder.join(name));
        let name = placed(reader, ReadingPackage::open(files, &reads, trust, deadline))?.name();
        let mut names = vec![name, placed(layout, LayoutPackage::open(files, &lays, trust, deadline))?.name()];
        let beside = |kind| sole_if_any(&lying, kind).map_err(|amiss| unwhole(amiss.to_string()));
        let (lines, describer) = (beside(LINES_KIND)?, beside(DESCRIBING_KIND)?);
        if let Some(found) = lines {
            names.push(placed(found, LinesPackage::open(files, &folder.join(found), trust, deadline))?.name());
        }
        if let Some(found) = describer {
            names.push(placed(found, DescribingPackage::open(files, &folder.join(found), trust, deadline))?.name());
        }
        let [lines, describer] = [lines, describer].map(|found| found.map(|part| folder.join(part)));
        Ok(Self { name, weights: joined_names(&names), reader: reads, layout: lays, lines, describer })
    }

    #[must_use]
    pub const fn name(&self) -> ContentHash {
        self.name
    }

    #[must_use]
    pub const fn weights(&self) -> ContentHash {
        self.weights
    }

    #[must_use]
    pub fn reader(&self) -> &Path {
        &self.reader
    }

    #[must_use]
    pub fn layout(&self) -> &Path {
        &self.layout
    }

    #[must_use]
    pub fn parts(&self) -> Vec<ReadingPart<'_>> {
        let part = |kind, folder| ReadingPart { kind, folder };
        let needed = [part(READING_KIND, self.reader()), part(LAYOUT_KIND, self.layout())];
        let lines = self.lines().map(|folder| part(LINES_KIND, folder));
        let describer = self.describer().map(|folder| part(DESCRIBING_KIND, folder));
        needed.into_iter().chain(lines).chain(describer).collect()
    }

    #[must_use]
    pub fn lines(&self) -> Option<&Path> {
        self.lines.as_deref()
    }

    #[must_use]
    pub fn describer(&self) -> Option<&Path> {
        self.describer.as_deref()
    }
}
