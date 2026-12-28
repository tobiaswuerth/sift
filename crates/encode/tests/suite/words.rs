use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_encode::words::RowWords;
use sift_encode::{TextRole, WorkerFault};
use sift_model::package::{PackageWords, Trust};
use sift_store::disk::Disk;
use sift_testkit::clock::Still;
use sift_testkit::tiny::{TinyModel, id, packaged_long, packaged_with};
use tempfile::TempDir;

use crate::rig::Tested;

pub(crate) fn words_at(path: &Path) -> Result<PackageWords, Box<dyn std::error::Error>> {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(30));
    Ok(PackageWords::open(&Disk::from(clock), path, Trust::Name, deadline)?)
}

pub(crate) fn row_words(query: &str, passage: &str) -> Result<(TempDir, RowWords), Box<dyn std::error::Error>> {
    let folder = tempfile::tempdir()?;
    let path = packaged_with(folder.path(), TinyModel::Qwen3, query, passage)?;
    let words = RowWords::load(&words_at(&path)?)?;
    Ok((folder, words))
}

#[test]
fn a_loaded_model_is_told_by_the_name_width_and_longest_row_of_its_package() -> Tested {
    let folder = tempfile::tempdir()?;
    let path = packaged_with(folder.path(), TinyModel::Qwen3, "", "")?;
    let package = words_at(&path)?;
    let told = RowWords::load(&package)?.told();
    assert_eq!(told.package, package.name());
    assert_eq!((told.width, told.longest), (package.formula().width, package.formula().longest_row()));
    Ok(())
}

#[test]
fn tokens_start_with_the_query_or_the_passage_prompt() -> Tested {
    let (_folder, prompted) = row_words("amber ", "basalt ")?;
    let (word, amber, basalt) =
        (id("cedar").ok_or("a word")?, id("amber").ok_or("a word")?, id("basalt").ok_or("a word")?);
    assert_eq!(prompted.tokens("cedar", TextRole::Query)?, [1, amber, word, 2]);
    assert_eq!(prompted.tokens("cedar", TextRole::Passage)?, [1, basalt, word, 2]);
    let (_plain_folder, plain) = row_words("", "")?;
    assert_eq!(plain.tokens("cedar", TextRole::Query)?, [1, word, 2]);
    Ok(())
}

#[test]
fn a_pair_is_the_query_and_the_passage_without_prompts() -> Tested {
    let (_folder, words) = row_words("amber ", "basalt ")?;
    let (query, passage) = (id("cedar").ok_or("a word")?, id("amber").ok_or("a word")?);
    assert_eq!(words.pair("cedar", "amber")?, [1, query, 2, passage, 2]);
    Ok(())
}

#[test]
fn a_text_longer_than_the_model_takes_is_cut_to_what_it_takes() -> Tested {
    let (_folder, words) = row_words("", "")?;
    let longest = usize::try_from(words.told().longest)?;
    let long = "cedar ".repeat(longest.saturating_add(10));
    for role in [TextRole::Query, TextRole::Passage] {
        assert_eq!(words.tokens(&long, role)?.len(), longest);
    }
    Ok(())
}

#[test]
fn a_text_longer_than_the_engines_take_is_cut_at_4096_tokens_though_its_recipe_allows_8192() -> Tested {
    let folder = tempfile::tempdir()?;
    let path = packaged_long(folder.path(), 8192)?;
    let package = words_at(&path)?;
    assert_eq!(package.formula().most_tokens, 8192);
    let words = RowWords::load(&package)?;
    assert_eq!(words.told().longest, 4096);
    assert_eq!(words.tokens(&"cedar ".repeat(5000), TextRole::Passage)?.len(), 4096);
    Ok(())
}

#[test]
fn a_model_that_takes_no_more_than_the_marks_of_a_pair_refuses_it_with_its_reason() -> Tested {
    let folder = tempfile::tempdir()?;
    let path = packaged_long(folder.path(), 3)?;
    let words = RowWords::load(&words_at(&path)?)?;
    let said = "the model's tokenizer.json cannot be used: it adds 3 tokens of its own to a pair of texts, \
                and the model takes no more than 3 in all";
    assert_eq!(words.pair("cedar", "amber"), Err(WorkerFault::Refused(said.to_owned())));
    Ok(())
}
