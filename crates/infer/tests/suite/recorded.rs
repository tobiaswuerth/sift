use std::error::Error;
use std::path::Path;

use sift_model::package::Package;
use sift_model::tokens::Tokens;
use sift_testkit::tiny::{TinyModel, tokenizer, write};

use tempfile::TempDir;

use crate::Tested;
use crate::rig::packed_open;

const FIRST: &str = "A short note.";
const SECOND: &str = "The river runs to the sea.";
const LAST: &str = "Der Fluss fließt durch das grüne Tal bis zur Küste.";
const SENTENCES: usize = 24;
const CONFIG: &str = "config.json";

pub(crate) struct Recorded {
    pub(crate) package: Package,
    pub(crate) output: TempDir,
}

pub(crate) fn made_in(kind: TinyModel, places: u32) -> Result<Recorded, Box<dyn Error>> {
    let folder = tempfile::tempdir()?;
    write(folder.path(), kind)?;
    placed(folder.path(), places)?;
    let prompts = r#"{"prompts":{"query":"Query: ","document":"Passage: "}}"#;
    if kind != TinyModel::Ranker {
        std::fs::write(folder.path().join("config_sentence_transformers.json"), prompts)?;
    }
    let output = tempfile::tempdir()?;
    let width = if kind == TinyModel::Ranker { 1 } else { 16 };
    let packed = sift_infer::pack::pack(folder.path(), output.path(), width, sift_testkit::runtime::shared()?)?;
    Ok(Recorded { package: packed_open(&packed.path)?, output })
}

fn made(kind: TinyModel, places: u32) -> Result<Package, Box<dyn Error>> {
    Ok(made_in(kind, places)?.package)
}

pub(crate) fn placed(folder: &Path, places: u32) -> Tested {
    let path = folder.join(CONFIG);
    let text = std::fs::read_to_string(&path)?;
    let stated = "\"max_position_embeddings\": 64";
    assert!(text.contains(stated), "{text}");
    std::fs::write(&path, text.replace(stated, &format!("\"max_position_embeddings\": {places}")))?;
    Ok(())
}

fn rows(package: &Package) -> Vec<Vec<u32>> {
    package.reference().cases().iter().map(|case| case.ids.clone()).collect()
}

#[test]
fn an_embedders_reference_holds_each_sentence_the_row_of_one_token_and_the_longest_row() -> Tested {
    for (places, longest) in [(40, 40), (512, 512), (600, 512)] {
        let rows = rows(&made(TinyModel::Qwen3, places)?);
        let tokens = Tokens::load(tokenizer().as_bytes(), places)?;
        assert_eq!(rows.len(), SENTENCES.saturating_add(2));
        for (place, sentence) in [(0, FIRST), (1, SECOND), (SENTENCES.saturating_sub(1), LAST)] {
            assert_eq!(rows.get(place), Some(&tokens.ids(sentence)?), "{place}");
        }
        assert_eq!(rows.get(SENTENCES), Some(&vec![1]));
        assert_eq!(rows.last().map(Vec::len), Some(longest), "{places}");
    }
    Ok(())
}

#[test]
fn a_rankers_reference_holds_each_sentence_paired_with_the_next() -> Tested {
    let rows = rows(&made(TinyModel::Ranker, 64)?);
    let tokens = Tokens::load(tokenizer().as_bytes(), 64)?;
    assert_eq!(rows.len(), SENTENCES.saturating_add(2));
    assert_eq!(rows.first(), Some(&tokens.pair(FIRST, SECOND)?));
    assert_eq!(rows.get(SENTENCES.saturating_sub(1)), Some(&tokens.pair(LAST, FIRST)?));
    assert_eq!(rows.get(SENTENCES), Some(&vec![1]));
    let longest = rows.last().ok_or("a longest row")?;
    assert_eq!(longest.len(), 64);
    let opening = tokens.ids(FIRST)?;
    assert_eq!(longest.get(..opening.len()), Some(opening.as_slice()));
    Ok(())
}

#[test]
fn a_recipe_says_what_the_published_model_says() -> Tested {
    let package = made(TinyModel::ModernBert, 40)?;
    let formula = package.formula();
    assert_eq!((formula.query.as_str(), formula.passage.as_str()), ("Query: ", "Passage: "));
    let highest = Tokens::load(tokenizer().as_bytes(), 40)?.highest().ok_or("a vocabulary")?;
    assert_eq!(formula.cosine.to_bits(), 0.999_f64.to_bits());
    assert_eq!((formula.most_tokens, formula.vocabulary), (40, highest.saturating_add(1)));
    Ok(())
}
