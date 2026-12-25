use std::path::{Path, PathBuf};

use sift_core::hash::ContentHash;
use sift_core::time::Deadline;
use sift_store::files::Files;

use crate::formula::{NumbersAsked, ScoredAsked, ScoredLists, fault, fitting_numbers, object, scored};
use crate::json;
use crate::layout_recipe::{LAYOUT_KIND, LayoutParts, LayoutRecipe};
use crate::package::{
    Device, Pieces, Trust, bounded, named_as, named_by_contents, of_file, of_kind, refuse_empty_files,
    require_same_name, stated,
};
use crate::unfit::Unfit;

pub const LAYOUT_SURE_SLACK: f64 = 0.05;
pub const LAYOUT_BOX_SLACK: f64 = 0.01;
pub const BOUNDS_NUMBERS: usize = 4;
const MOST_LAYOUT_REFERENCE: u64 = 1 << 20;
const LAYOUT_REFERENCE_KEYS: [&str; 3] = ["kinds", "sure", "bounds"];
const MOST_FOUND: usize = 64;
const PAGE_COLOURS: usize = 3;
const PAGE_WHITE: u8 = 255;
const PAGE_INK: u8 = 40;
const PAGE_GREY: usize = 96;
const PAGE_GREY_SPAN: usize = 64;
const PAGE_LINES: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutCandidate {
    pub kind: u32,
    pub sure: f64,
    pub bounds: [f64; BOUNDS_NUMBERS],
}

impl LayoutCandidate {
    fn near(&self, other: &Self) -> bool {
        let close = self.bounds.iter().zip(&other.bounds).all(|(one, two)| (one - two).abs() <= LAYOUT_BOX_SLACK);
        self.kind == other.kind && close && (self.sure - other.sure).abs() <= LAYOUT_SURE_SLACK
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayoutReference {
    pub found: Vec<LayoutCandidate>,
}

fn page_byte(side: usize, row: usize, column: usize) -> u8 {
    let part = |hundredths: usize| side.saturating_mul(hundredths).div_euclid(100);
    let within = |place: usize, from: usize, until: usize| place >= part(from) && place < part(until);
    let line = row.checked_div(side.div_euclid(PAGE_LINES).max(1)).unwrap_or(0);
    if within(row, 10, 45) && within(column, 10, 90) && line.rem_euclid(2) == 1 {
        return PAGE_INK;
    }
    if within(row, 55, 85) && within(column, 20, 80) {
        let shade = row.saturating_mul(7).saturating_add(column.saturating_mul(13)).rem_euclid(PAGE_GREY_SPAN);
        return u8::try_from(PAGE_GREY.saturating_add(shade)).unwrap_or(PAGE_WHITE);
    }
    PAGE_WHITE
}

impl LayoutReference {
    pub fn read(bytes: &[u8]) -> Result<Self, Unfit> {
        let parsed = json::parsed(bytes, fault)?;
        let map = object(&parsed, "the reference", &LAYOUT_REFERENCE_KEYS)?;
        let asked = ScoredAsked { key: "kinds", one: "kind", most: MOST_FOUND };
        let ScoredLists { whole: kinds, sure: shares } = scored(map, &asked)?;
        let most = MOST_FOUND.saturating_mul(BOUNDS_NUMBERS);
        let flat = fitting_numbers(map, &NumbersAsked { key: "bounds", most, fits: f64::is_finite })?;
        let flat = flat.ok_or_else(|| fault("has in `bounds` what is no number"))?;
        if shares.len() != kinds.len() || flat.len() != kinds.len().saturating_mul(BOUNDS_NUMBERS) {
            let (boxes, sure, count) = (flat.len(), shares.len(), kinds.len());
            return Err(fault(format!("lists {sure} `sure` and {boxes} `bounds` for {count} `kinds`")));
        }
        let boxes = flat.as_chunks::<BOUNDS_NUMBERS>().0.iter();
        let found = kinds.iter().zip(&shares).zip(boxes);
        let found = found.map(|((kind, sure), bounds)| LayoutCandidate { kind: *kind, sure: *sure, bounds: *bounds });
        Ok(Self { found: found.collect() })
    }

    #[must_use]
    pub fn text(&self) -> String {
        let kinds: Vec<String> = self.found.iter().map(|found| found.kind.to_string()).collect();
        let sure: Vec<String> = self.found.iter().map(|found| format!("{:.4}", found.sure)).collect();
        let bounds = self.found.iter().flat_map(|found| found.bounds).map(|number| format!("{number:.5}"));
        let bounds: Vec<String> = bounds.collect();
        format!("{{\"kinds\":[{}],\"sure\":[{}],\"bounds\":[{}]}}", kinds.join(","), sure.join(","), bounds.join(","))
    }

    #[must_use]
    pub fn unlike(&self, seen: &[LayoutCandidate]) -> Option<usize> {
        self.found.iter().position(|wanted| !seen.iter().any(|candidate| wanted.near(candidate)))
    }

    #[must_use]
    pub fn pixels(side: u32) -> Vec<u8> {
        let side = usize::try_from(side).unwrap_or(usize::MAX);
        let cells = (0..side).flat_map(|row| (0..side).map(move |column| (row, column)));
        let plane: Vec<u8> = cells.map(|(row, column)| page_byte(side, row, column)).collect();
        (0..PAGE_COLOURS).flat_map(|_colour| plane.iter().copied()).collect()
    }
}

#[derive(Clone)]
pub struct LayoutPackage {
    folder: PathBuf,
    name: ContentHash,
    recipe: LayoutRecipe,
    reference: LayoutReference,
}

impl LayoutPackage {
    pub fn open(files: &dyn Files, folder: &Path, trust: Trust, deadline: Deadline) -> Result<Self, Unfit> {
        let name = named_as(files, folder)?;
        let recipe = LayoutRecipe::read(&stated(files, folder, deadline)?)?;
        refuse_empty_files(files, folder, &recipe.listed())?;
        let held = bounded(files, folder, &recipe.files.reference, MOST_LAYOUT_REFERENCE, deadline)?;
        let reference = LayoutReference::read(&held).map_err(|unfit| of_file(&recipe.files.reference, unfit))?;
        if trust == Trust::Contents {
            require_same_name(name, Self::identity(files, folder, deadline)?)?;
        }
        Ok(Self { folder: folder.to_owned(), name, recipe, reference })
    }

    pub fn is_one(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<bool, Unfit> {
        of_kind(files, folder, LAYOUT_KIND, deadline)
    }

    pub fn identity(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<ContentHash, Unfit> {
        let recipe = LayoutRecipe::read(&stated(files, folder, deadline)?)?;
        named_by_contents(files, folder, &recipe.listed(), deadline)
    }

    #[must_use]
    pub const fn name(&self) -> ContentHash {
        self.name
    }

    #[must_use]
    pub const fn recipe(&self) -> &LayoutRecipe {
        &self.recipe
    }

    #[must_use]
    pub const fn reference(&self) -> &LayoutReference {
        &self.reference
    }

    #[must_use]
    pub fn files(&self, device: Device) -> Pieces {
        let parts: &LayoutParts = match device {
            Device::Gpu => &self.recipe.files.gpu,
            Device::Cpu => &self.recipe.files.cpu,
        };
        Pieces { graph: self.folder.join(&parts.graph), weights: self.folder.join(&parts.weights) }
    }
}
