use std::fs;

use serde_json::Value;

use crate::rig::{Hosted, Tested, synced_words};

fn noted(sections: usize) -> Result<Option<Value>, Box<dyn std::error::Error>> {
    let texts = |count: usize| "# gull\n\nfeather\n\n".repeat(count);
    let gone = format!("---\nkind: old\n---\n{}", texts(sections));
    let held = format!("---\nkind: new\n---\n{}", texts(5_500));
    let hosted = Hosted::filed(&[("gone.md", &gone), ("held.md", &held)])?;
    fs::remove_file(hosted.rig.dir.path().join("data/docs/gone.md"))?;
    hosted.engine.call(&synced_words())?;
    let (code, body) = hosted.value("/v1/collections", "{}")?;
    assert_eq!((code, body.pointer("/collections/0/documents")), (200, Some(&Value::from(1))));
    Ok(body.pointer("/collections/0/note").cloned())
}

#[test]
fn the_door_says_that_values_of_removed_documents_may_still_be_counted_only_where_they_may() -> Tested {
    let told = "values of documents removed since the last merge may still be counted";
    assert_eq!(noted(1_024)?, Some(Value::from(told)));
    assert_eq!(noted(1_023)?, None);
    Ok(())
}
