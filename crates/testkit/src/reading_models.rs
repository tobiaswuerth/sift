use std::collections::BTreeMap;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::{Clock, Deadline};
use sift_model::describing_package::DescribingPackage;
use sift_model::describing_recipe::DescribingRecipe;
use sift_model::layout_package::{LayoutPackage, LayoutReference};
use sift_model::layout_recipe::{LayoutNames, LayoutParts, LayoutRecipe};
use sift_model::lines_package::{LinesPackage, LinesReference, letters_text};
use sift_model::lines_recipe::{LinesNames, LinesRecipe};
use sift_model::reading_package::{ReadingPackage, ReadingReference};
use sift_model::reading_recipe::{ReaderNames, ReaderParts, ReadingRecipe};
use sift_model::unfit::Unfit;
use sift_store::files::Files;

use crate::clock::Still;
use crate::memory::Memory;
use crate::tiny_describer::describer_tokenizer;
use crate::tiny_layout::{CellScores, PLAN_SIDE, published_layout};
use crate::tiny_lines::TINY_LETTERS;
use crate::tiny_reader::{published, reader_tokenizer};

const NAMING_PATIENCE: Duration = Duration::from_secs(60);
const RECIPE: &str = "package.json";
const WORDS_OF_REFERENCE: u32 = 1;

type Identity = fn(&dyn Files, &Path, Deadline) -> Result<ContentHash, Unfit>;
type Stubbed = Result<PathBuf, Box<dyn Error>>;

fn reader_parts(folder: &str) -> ReaderParts {
    let named = |name: &str| format!("{folder}/{name}");
    ReaderParts {
        decoder: named("decoder.onnx"),
        fold: named("fold.onnx"),
        seat: named("seat.onnx"),
        blank: named("blank.onnx"),
        stack: named("stack.onnx"),
        weights: named("weights.safetensors"),
        sight: named("sight/sight.onnx"),
        sight_weights: named("sight/weights.safetensors"),
    }
}

fn reading_recipe() -> ReadingRecipe {
    let (tokenizer, reference) = ("tokenizer.json".to_owned(), "reference.json".to_owned());
    ReadingRecipe {
        vocabulary: 40,
        most_words: 64,
        layers: 2,
        hidden: 32,
        kv_heads: 2,
        head_dim: 16,
        patch: 2,
        merge: 2,
        side: 3,
        least_pixels: 16,
        most_pixels: 4096,
        files: ReaderNames { tokenizer, reference, gpu: reader_parts("gpu"), cpu: reader_parts("cpu") },
    }
}

fn layout_recipe() -> LayoutRecipe {
    let parts = |folder: &str| LayoutParts {
        graph: format!("{folder}/layout.onnx"),
        weights: format!("{folder}/weights.safetensors"),
    };
    let files = LayoutNames { reference: "reference.json".to_owned(), gpu: parts("gpu"), cpu: parts("cpu") };
    LayoutRecipe { side: 64, queries: 6, labels: vec!["text".to_owned()], files }
}

#[must_use]
pub fn lines_recipe() -> LinesRecipe {
    let [letters, reference, detector, recogniser] =
        ["letters.json", "reference.json", "detector.onnx", "recogniser.onnx"].map(str::to_owned);
    LinesRecipe { strip: 64, classes: 8, files: LinesNames { letters, reference, detector, recogniser } }
}

fn told(listed: &[&str], word: &str) -> BTreeMap<String, String> {
    listed.iter().map(|file| ((*file).to_owned(), word.to_owned())).collect()
}

fn placed(files: &dyn Files, shelf: &Path, held: &BTreeMap<String, String>, identity: Identity) -> Stubbed {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let (deadline, draft) = (Deadline::within(clock.as_ref(), NAMING_PATIENCE), Memory::from(clock));
    let write = |to: &dyn Files, place: &Path| {
        held.iter().try_for_each(|(file, text)| to.write(&place.join(file), text.as_bytes()))
    };
    write(&draft, shelf)?;
    let folder = shelf.join(identity(&draft, shelf, deadline)?.to_string());
    write(files, &folder)?;
    Ok(folder)
}

fn filled(
    told: BTreeMap<String, String>,
    names: &ReaderNames,
    tokenizer: String,
    recipe: String,
) -> BTreeMap<String, String> {
    let mut held = told;
    let reference = ReadingReference { height: 8, width: 12, words: vec![7, 12], sure: vec![0.9, 0.4] };
    held.insert(names.tokenizer.clone(), tokenizer);
    held.insert(names.reference.clone(), reference.text());
    held.insert(RECIPE.to_owned(), recipe);
    held
}

fn word_stub(files: &dyn Files, shelf: &Path, word: &str, texts: [String; 2], identity: Identity) -> Stubbed {
    let names = reading_recipe();
    let [recipe, tokenizer] = texts;
    let held = filled(told(&names.listed(), word), &names.files, tokenizer, recipe);
    placed(files, shelf, &held, identity)
}

pub fn reader_stub(files: &dyn Files, shelf: &Path, word: &str) -> Stubbed {
    word_stub(files, shelf, word, [reading_recipe().text(), reader_tokenizer()], ReadingPackage::identity)
}

#[must_use]
pub fn describing_recipe() -> DescribingRecipe {
    let ReadingRecipe { vocabulary, most_words, layers, hidden, kv_heads, head_dim, patch, merge, files, .. } =
        reading_recipe();
    DescribingRecipe { vocabulary, most_words, layers, hidden, kv_heads, head_dim, patch, merge, longest: 24, files }
}

pub fn describer_stub(files: &dyn Files, shelf: &Path, word: &str) -> Stubbed {
    word_stub(files, shelf, word, [describing_recipe().text(), describer_tokenizer()], DescribingPackage::identity)
}

pub fn layout_stub(files: &dyn Files, shelf: &Path, word: &str) -> Stubbed {
    let recipe = layout_recipe();
    let mut held = told(&recipe.listed(), word);
    held.insert(recipe.files.reference.clone(), LayoutReference { found: Vec::new() }.text());
    held.insert(RECIPE.to_owned(), recipe.text());
    placed(files, shelf, &held, LayoutPackage::identity)
}

pub fn lines_stub(files: &dyn Files, shelf: &Path, word: &str) -> Stubbed {
    let recipe = lines_recipe();
    let mut held = told(&recipe.listed(), word);
    held.insert(recipe.files.letters.clone(), letters_text(&TINY_LETTERS.map(str::to_owned)));
    held.insert(recipe.files.reference.clone(), LinesReference { lines: vec!["cab".to_owned()] }.text());
    held.insert(RECIPE.to_owned(), recipe.text());
    placed(files, shelf, &held, LinesPackage::identity)
}

pub fn lay_stubs(files: &dyn Files, folder: &Path, word: &str) -> Result<(), Box<dyn Error>> {
    reader_stub(files, folder, word)?;
    layout_stub(files, folder, word)?;
    Ok(())
}

pub fn pack_both(folder: &Path) -> Result<(), Box<dyn Error>> {
    let runtime = crate::runtime::shared()?;
    let [reader, layout] = ["published-reader", "published-layout"].map(|name| folder.join(name));
    drop(published(&reader)?);
    drop(published_layout(&layout, PLAN_SIDE, CellScores::Varied)?);
    std::thread::scope(|threads| {
        let beside = threads.spawn(|| sift_infer::pack::pack(&layout, folder, 0, runtime));
        let read = sift_infer::pack::pack(&reader, folder, WORDS_OF_REFERENCE, runtime);
        let laid = beside.join().map_err(|lost| sift_sched::pool::broke(lost.as_ref()).to_string())?;
        drop([read?, laid?]);
        Ok(())
    })
}
