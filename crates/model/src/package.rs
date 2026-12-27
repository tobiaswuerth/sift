use std::path::{Path, PathBuf};

use sift_core::hash::{ContentHash, Hashing};
use sift_core::num::at;
use sift_core::time::Deadline;
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::formula::{Formula, Pair, Purpose, RECIPE_FILE, fault};
use crate::json;
use crate::reading::{hashed, within};
use crate::reference::{MOST_REFERENCE_BYTES, Reference};
use crate::tokens::{MOST_TOKENIZER, Tokens};
use crate::unfit::Unfit;
use crate::weights::Layout;

const MOST_RECIPE: u64 = 64 << 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Gpu,
    Cpu,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trust {
    Name,
    Contents,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pieces {
    pub graph: PathBuf,
    pub weights: PathBuf,
}

#[derive(Clone)]
pub struct PackageWords {
    name: ContentHash,
    formula: Formula,
    tokenizer: Vec<u8>,
}

impl PackageWords {
    pub fn open(files: &dyn Files, folder: &Path, trust: Trust, deadline: Deadline) -> Result<Self, Unfit> {
        let words = Self::read(files, folder, deadline)?;
        words.check()?;
        if trust == Trust::Contents && !alone(files, folder, &words.formula)? {
            require_same_name(words.name, Package::identity(files, folder, deadline)?)?;
        }
        Ok(words)
    }

    fn read(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<Self, Unfit> {
        let name = named_as(files, folder)?;
        let formula = formula(files, folder, deadline)?;
        let tokenizer = bounded(files, folder, &formula.files.tokenizer, MOST_TOKENIZER, deadline)?;
        Ok(Self { name, formula, tokenizer })
    }

    fn check(&self) -> Result<(), Unfit> {
        let beyond = Tokens::load(&self.tokenizer, self.formula.most_tokens)?.token_beyond(self.formula.vocabulary);
        beyond.map_or(Ok(()), |unknown| Err(Unfit::part(&self.formula.files.tokenizer, unknown)))
    }

    #[must_use]
    pub const fn name(&self) -> ContentHash {
        self.name
    }

    #[must_use]
    pub const fn formula(&self) -> &Formula {
        &self.formula
    }

    #[must_use]
    pub fn tokenizer(&self) -> &[u8] {
        &self.tokenizer
    }
}

impl AsRef<Self> for PackageWords {
    fn as_ref(&self) -> &Self {
        self
    }
}

impl AsRef<PackageWords> for Package {
    fn as_ref(&self) -> &PackageWords {
        &self.words
    }
}

fn alone(files: &dyn Files, folder: &Path, formula: &Formula) -> Result<bool, Unfit> {
    for file in listed(formula).into_iter().filter(|file| *file != formula.files.tokenizer) {
        match files.length(&folder.join(file)) {
            Err(Failure::Missing(_)) => {}
            Err(failure) => return Err(failure.into()),
            Ok(_length) => return Ok(false),
        }
    }
    Ok(true)
}

#[derive(Clone)]
pub struct Package {
    folder: PathBuf,
    words: PackageWords,
    reference: Reference,
    gpu: Layout,
    cpu: Layout,
}

impl Package {
    pub fn open(files: &dyn Files, folder: &Path, trust: Trust, deadline: Deadline) -> Result<Self, Unfit> {
        let words = PackageWords::read(files, folder, deadline)?;
        let formula = &words.formula;
        refuse_empty_files(files, folder, &listed(formula))?;
        let reference = reference(files, folder, formula, deadline)?;
        words.check()?;
        let gpu = Layout::read(files, &folder.join(&formula.files.gpu.weights), deadline)?;
        let cpu = Layout::read(files, &folder.join(&formula.files.cpu.weights), deadline)?;
        if trust == Trust::Contents {
            require_same_name(words.name, Self::identity(files, folder, deadline)?)?;
        }
        Ok(Self { folder: folder.to_owned(), words, reference, gpu, cpu })
    }

    pub fn identity(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<ContentHash, Unfit> {
        let formula = formula(files, folder, deadline)?;
        named_by_contents(files, folder, &listed(&formula), deadline)
    }

    #[must_use]
    pub const fn name(&self) -> ContentHash {
        self.words.name()
    }

    #[must_use]
    pub const fn formula(&self) -> &Formula {
        self.words.formula()
    }

    #[must_use]
    pub const fn reference(&self) -> &Reference {
        &self.reference
    }

    #[must_use]
    pub fn tokenizer(&self) -> &[u8] {
        self.words.tokenizer()
    }

    #[must_use]
    pub const fn header(&self, device: Device) -> &Layout {
        match device {
            Device::Gpu => &self.gpu,
            Device::Cpu => &self.cpu,
        }
    }

    #[must_use]
    pub fn files(&self, device: Device) -> Pieces {
        let pair: &Pair = match device {
            Device::Gpu => &self.formula().files.gpu,
            Device::Cpu => &self.formula().files.cpu,
        };
        Pieces { graph: self.folder.join(&pair.graph), weights: self.folder.join(&pair.weights) }
    }
}

pub(crate) fn listed(formula: &Formula) -> [&str; 6] {
    let files = &formula.files;
    [&files.tokenizer, &files.reference, &files.gpu.graph, &files.gpu.weights, &files.cpu.graph, &files.cpu.weights]
}

pub(crate) fn named_by_contents(
    files: &dyn Files,
    folder: &Path,
    listed: &[&str],
    deadline: Deadline,
) -> Result<ContentHash, Unfit> {
    let mut hashing = Hashing::default();
    hashing.add(hashed(files, &folder.join(RECIPE_FILE), deadline)?.bytes());
    for file in listed {
        hashing.add(hashed(files, &folder.join(file), deadline)?.bytes());
    }
    Ok(hashing.done())
}

pub(crate) fn named_by_recipe(
    files: &dyn Files,
    folder: &Path,
    listed: impl Fn(&[u8]) -> Result<Vec<String>, Unfit>,
    deadline: Deadline,
) -> Result<ContentHash, Unfit> {
    let names = listed(&stated(files, folder, deadline)?)?;
    named_by_contents(files, folder, &names.iter().map(String::as_str).collect::<Vec<&str>>(), deadline)
}

pub(crate) fn of_file(file: &str, unfit: Unfit) -> Unfit {
    if let Unfit::Part { what, .. } = &unfit { Unfit::part(file, what) } else { unfit }
}

pub(crate) fn named(folder: &Path) -> Result<ContentHash, Unfit> {
    let text = folder.file_name().map_or_default(|name| name.to_string_lossy().into_owned());
    ContentHash::parsed(&text).ok_or(Unfit::Name(text))
}

pub(crate) fn unpacked(files: &dyn Files, folder: &Path) -> Option<Unfit> {
    let recipe = files.length(&folder.join(RECIPE_FILE));
    matches!(recipe, Err(Failure::Missing(_))).then(|| Unfit::Unpacked(folder.to_owned()))
}

pub(crate) fn named_as(files: &dyn Files, folder: &Path) -> Result<ContentHash, Unfit> {
    named(folder).map_err(|unnamed| unpacked(files, folder).unwrap_or(unnamed))
}

pub(crate) fn refuse_empty_files(files: &dyn Files, folder: &Path, listed: &[&str]) -> Result<(), Unfit> {
    for file in listed {
        if files.length(&folder.join(file))? == 0 {
            return Err(Unfit::part(file, "is empty"));
        }
    }
    Ok(())
}

pub(crate) fn require_same_name(name: ContentHash, found: ContentHash) -> Result<(), Unfit> {
    if found == name {
        return Ok(());
    }
    Err(Unfit::Altered { named: name.to_string(), found: found.to_string() })
}

pub(crate) fn stated(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<Vec<u8>, Unfit> {
    let larger = || Unfit::part(RECIPE_FILE, format!("is larger than {} KiB", MOST_RECIPE >> 10));
    within(files, &folder.join(RECIPE_FILE), MOST_RECIPE, deadline)?.ok_or_else(larger)
}

pub(crate) fn kind_stated(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<String, Unfit> {
    let parsed = json::parsed(&stated(files, folder, deadline)?, fault)?;
    Ok(parsed.get("kind").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned())
}

pub(crate) fn of_kind(files: &dyn Files, folder: &Path, kind: &str, deadline: Deadline) -> Result<bool, Unfit> {
    Ok(kind_stated(files, folder, deadline)? == kind)
}

fn formula(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<Formula, Unfit> {
    Formula::read(&stated(files, folder, deadline)?)
}

pub(crate) fn bounded(
    files: &dyn Files,
    folder: &Path,
    file: &str,
    most: u64,
    deadline: Deadline,
) -> Result<Vec<u8>, Unfit> {
    let larger = || Unfit::part(file, format!("is larger than {} MiB", most >> 20));
    within(files, &folder.join(file), most, deadline)?.ok_or_else(larger)
}

fn reference(files: &dyn Files, folder: &Path, formula: &Formula, deadline: Deadline) -> Result<Reference, Unfit> {
    let file = formula.files.reference.as_str();
    let bytes = bounded(files, folder, file, MOST_REFERENCE_BYTES, deadline)?;
    let reference = Reference::read(&bytes).map_err(|unfit| of_file(file, unfit))?;
    let graph = reference.width();
    if formula.kind == Purpose::Ranking && graph != 1 {
        let what = format!("is of the kind ranking, but the graph answers with {graph} values");
        return Err(Unfit::part(RECIPE_FILE, what));
    }
    if formula.width != graph {
        let what = format!("states a width of {}, but the graph answers with {graph} values", formula.width);
        return Err(Unfit::part(RECIPE_FILE, what));
    }
    let most = at(formula.most_tokens);
    if let Some(case) = reference.cases().iter().find(|case| case.ids.len() > most) {
        let what =
            format!("holds a case of {} token ids, more than the recipe's most_tokens of {most}", case.ids.len());
        return Err(Unfit::part(file, what));
    }
    Ok(reference)
}
