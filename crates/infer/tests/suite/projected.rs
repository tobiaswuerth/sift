use std::error::Error;
use std::path::Path;

use sift_testkit::tiny::{TinyModel, WIDE, write};
use tempfile::TempDir;

use crate::Tested;
use crate::golden;
use crate::rig::{GOLDEN_NEAR, WIDTH, apart, load};
use crate::weights::{Tensor, read, save};

const POOLING: &str = "1_Pooling/config.json";
const PROJECTION: &str = "linear.weight";
const TABLE: &str = "embed_tokens.weight";
const CLASSIFIER: &str = "classifier.weight";

fn pooled(kind: TinyModel, stated: &str) -> Result<TempDir, Box<dyn Error>> {
    let folder = tempfile::tempdir()?;
    write(folder.path(), kind)?;
    let text = format!("{{\"pooling_mode_mean_tokens\": true{stated}}}");
    std::fs::write(folder.path().join(POOLING), text)?;
    Ok(folder)
}

fn refusal(folder: &Path, width: u32) -> Result<String, Box<dyn Error>> {
    let to = tempfile::tempdir()?;
    let packed = sift_infer::pack::pack(folder, to.path(), width, sift_testkit::runtime::shared()?);
    Ok(packed.err().ok_or("the model was packed")?.to_string())
}

fn unused(given: usize) -> String {
    format!(
        "the weights hold a projection to {given} values (`{PROJECTION}`), which the model's settings do not put to \
         use: sift does not pack such a model, so use another one"
    )
}

fn holding(folder: &Path, name: &str, sides: Vec<u64>) -> Result<(), Box<dyn Error>> {
    let path = folder.join("model.safetensors");
    let mut held = read(&path)?;
    let count = usize::try_from(sides.iter().product::<u64>())?;
    held.insert(name.to_owned(), Tensor { sides, values: vec![0.25; count] });
    save(&path, &held, None)
}

#[test]
fn a_projection_is_applied_in_either_spelling_of_its_width() -> Tested {
    let wanted = golden::expected(TinyModel::Qwen3Wide)?;
    for spelled in ["embedding_dimension", "word_embedding_dimension"] {
        let folder = pooled(TinyModel::Qwen3Wide, &format!(", \"{spelled}\": {WIDE}"))?;
        let (_package, mut loaded) = load(folder.path())?;
        let found = loaded.embed(&[golden::ROW.to_vec()])?;
        let gap = apart(found.get(..wanted.len()).ok_or("the golden length")?, &wanted);
        assert!(gap < GOLDEN_NEAR, "{spelled}: differing by {gap}");
    }
    Ok(())
}

#[test]
fn a_projection_that_the_graph_would_leave_out_is_refused() -> Tested {
    for stated in [String::new(), format!(", \"embedding_dimension\": {WIDTH}")] {
        let folder = pooled(TinyModel::Qwen3Wide, &stated)?;
        for width in [16, 1024] {
            assert_eq!(refusal(folder.path(), width)?, unused(WIDE), "{stated} to {width}");
        }
    }
    let square = pooled(TinyModel::Qwen3, "")?;
    holding(square.path(), PROJECTION, vec![16, 16])?;
    assert_eq!(refusal(square.path(), 16)?, unused(WIDTH));
    let ranker = tempfile::tempdir()?;
    write(ranker.path(), TinyModel::Ranker)?;
    holding(ranker.path(), PROJECTION, vec![8, 16])?;
    assert_eq!(refusal(ranker.path(), 1)?, unused(8));
    Ok(())
}

#[test]
fn a_table_of_words_that_is_a_single_number_is_told_as_lacking() -> Tested {
    let folder = pooled(TinyModel::Qwen3, "")?;
    let names = read(&folder.path().join("model.safetensors"))?;
    let table = names.keys().find(|name| name.ends_with(TABLE)).ok_or("a table")?.clone();
    holding(folder.path(), &table, Vec::new())?;
    assert_eq!(refusal(folder.path(), 16)?, format!("the weights lack the tensor `{table}`"));
    Ok(())
}

#[test]
fn a_ranking_model_that_gives_more_than_one_score_is_refused() -> Tested {
    let folder = tempfile::tempdir()?;
    write(folder.path(), TinyModel::Ranker)?;
    holding(folder.path(), CLASSIFIER, vec![2, 16])?;
    assert_eq!(
        refusal(folder.path(), 1)?,
        "the ranking model gives 2 scores for a pair of texts, where sift reads one: use a ranking model of one label"
    );
    Ok(())
}

#[test]
fn a_tokenizer_that_knows_a_token_the_model_has_no_row_for_is_refused_before_anything_is_written() -> Tested {
    let (folder, to) = (tempfile::tempdir()?, tempfile::tempdir()?);
    write(folder.path(), TinyModel::Qwen3)?;
    let path = folder.path().join("tokenizer.json");
    let text = std::fs::read_to_string(&path)?;
    std::fs::write(&path, text.replacen("\"<unk>\": 0", "\"<unk>\": 0, \"beyond\": 5000", 1))?;
    let packed = sift_infer::pack::pack(folder.path(), to.path(), 16, sift_testkit::runtime::shared()?);
    let said = packed.err().ok_or("the model was packed")?.to_string();
    let wanted = "the model's tokenizer.json cannot be used: it knows the token 5000, which the model's table of ";
    assert!(said.starts_with(wanted) && said.ends_with(" rows lacks"), "{said}");
    assert_eq!(std::fs::read_dir(to.path())?.count(), 0);
    Ok(())
}
