use std::path::{Path, PathBuf};

use sift_core::hash::{ContentHash, Hashing};
use sift_core::num::at;
use sift_core::time::Deadline;
use sift_store::files::Files;

use crate::formula::{Formula, Pair, Purpose, RECIPE_FILE};
use crate::reading::{hashed, whole};
use crate::reference::{MOST_REFERENCE_BYTES, Reference};
use crate::tokens::Tokens;
use crate::unfit::Unfit;
use crate::weights::Layout;

const MOST_RECIPE: u64 = 64 << 10;
const NAME_DIGITS: usize = 64;
const DIGIT_BASE: u32 = 16;
const DIGITS_PER_BYTE: usize = 2;
const NIBBLE_BITS: u32 = 4;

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

pub struct Package {
    folder: PathBuf,
    name: ContentHash,
    formula: Formula,
    reference: Reference,
    tokenizer: Vec<u8>,
    gpu: Layout,
    cpu: Layout,
}

impl Package {
    pub fn open(files: &dyn Files, folder: &Path, trust: Trust, deadline: Deadline) -> Result<Self, Unfit> {
        let name = named(folder)?;
        let formula = formula(files, folder, deadline)?;
        for file in listed(&formula) {
            if files.length(&folder.join(file))? == 0 {
                return Err(Unfit::part(file, "is empty"));
            }
        }
        let tokenizer = whole(files, &folder.join(&formula.files.tokenizer), deadline)?;
        Tokens::load(&tokenizer, formula.most_tokens)?;
        let reference = reference(files, folder, &formula, deadline)?;
        let gpu = Layout::read(files, &folder.join(&formula.files.gpu.weights), deadline)?;
        let cpu = Layout::read(files, &folder.join(&formula.files.cpu.weights), deadline)?;
        if trust == Trust::Contents {
            let found = Self::identity(files, folder, deadline)?;
            if found != name {
                return Err(Unfit::Altered { named: name.to_string(), found: found.to_string() });
            }
        }
        Ok(Self { folder: folder.to_owned(), name, formula, reference, tokenizer, gpu, cpu })
    }

    pub fn identity(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<ContentHash, Unfit> {
        let formula = formula(files, folder, deadline)?;
        let mut hashing = Hashing::default();
        hashing.add(hashed(files, &folder.join(RECIPE_FILE), deadline)?.bytes());
        for file in listed(&formula) {
            hashing.add(hashed(files, &folder.join(file), deadline)?.bytes());
        }
        Ok(hashing.done())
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
    pub const fn reference(&self) -> &Reference {
        &self.reference
    }

    #[must_use]
    pub fn tokenizer(&self) -> &[u8] {
        &self.tokenizer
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
            Device::Gpu => &self.formula.files.gpu,
            Device::Cpu => &self.formula.files.cpu,
        };
        Pieces { graph: self.folder.join(&pair.graph), weights: self.folder.join(&pair.weights) }
    }
}

pub(crate) fn listed(formula: &Formula) -> [&str; 6] {
    let files = &formula.files;
    [&files.tokenizer, &files.reference, &files.gpu.graph, &files.gpu.weights, &files.cpu.graph, &files.cpu.weights]
}

fn named(folder: &Path) -> Result<ContentHash, Unfit> {
    let text = folder.file_name().map_or_default(|name| name.to_string_lossy().into_owned());
    digest(&text).ok_or(Unfit::Name(text))
}

pub(crate) fn digest(text: &str) -> Option<ContentHash> {
    let digits = text.chars().map(|digit| digit.to_digit(DIGIT_BASE)).collect::<Option<Vec<u32>>>()?;
    if digits.len() != NAME_DIGITS {
        return None;
    }
    let mut bytes = [0_u8; NAME_DIGITS / DIGITS_PER_BYTE];
    let (pairs, _) = digits.as_chunks::<DIGITS_PER_BYTE>();
    for (slot, [high, low]) in bytes.iter_mut().zip(pairs) {
        let [byte, ..] = ((high << NIBBLE_BITS) | low).to_le_bytes();
        *slot = byte;
    }
    Some(ContentHash::from_bytes(bytes))
}

fn formula(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<Formula, Unfit> {
    let path = folder.join(RECIPE_FILE);
    if files.length(&path)? > MOST_RECIPE {
        return Err(Unfit::part(RECIPE_FILE, format!("is larger than {} KiB", MOST_RECIPE >> 10)));
    }
    Formula::read(&whole(files, &path, deadline)?)
}

fn reference(files: &dyn Files, folder: &Path, formula: &Formula, deadline: Deadline) -> Result<Reference, Unfit> {
    let file = formula.files.reference.as_str();
    let path = folder.join(file);
    if files.length(&path)? > MOST_REFERENCE_BYTES {
        return Err(Unfit::part(file, format!("is larger than {} MiB", MOST_REFERENCE_BYTES >> 20)));
    }
    let reference = Reference::read(&whole(files, &path, deadline)?)?;
    let graph = reference.width();
    if formula.kind == Purpose::Ranking && graph != 1 {
        let what = format!("is of the kind ranking, but the graph answers with {graph} values");
        return Err(Unfit::part(RECIPE_FILE, what));
    }
    if formula.width > graph {
        let what = format!("asks for a width of {}, but the graph gives only {graph}", formula.width);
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
