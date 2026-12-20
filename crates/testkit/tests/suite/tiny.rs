use std::fs;

use sift_testkit::tiny::{Pooled, TinyModel, packaged_with};

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn a_tiny_package_escapes_quotes_and_backslashes_in_its_prompts() -> Tested {
    let folder = tempfile::tempdir()?;
    let path = packaged_with(folder.path(), TinyModel::Qwen3, Pooled::Last, "a\"b\\c", "say \"hi\"")?;
    assert!(path.is_dir());
    let prompts = fs::read_to_string(folder.path().join("tiny-published").join("config_sentence_transformers.json"))?;
    assert_eq!(prompts, r#"{"prompts":{"query":"a\"b\\c","document":"say \"hi\""}}"#);
    Ok(())
}
