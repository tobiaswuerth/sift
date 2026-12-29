use std::fs;

use sift_core::held::Asker;
use sift_engine::access::Rights;
use sift_engine::call::{Call, Wait};
use sift_engine::config::{Origin, Remote, Secret};
use sift_engine::engine::call_with;
use sift_engine::reply::{Described, Reply};

use crate::fakes::Scripted;
use crate::rig::{Rig, Tested, listed, sync};
use crate::tokens::granted;

const TOLD: &str = "values of documents removed since the last merge may still be counted";

fn aged(sections: usize) -> Result<[Option<String>; 2], Box<dyn std::error::Error>> {
    let rig = Rig::new()?;
    let texts = |count: usize| "# gull\n\nfeather\n\n".repeat(count);
    let gone = format!("---\nkind: old\n---\n{}", texts(sections));
    let held = format!("---\nkind: new\n---\n{}", texts(5_500));
    let folder = rig.folder("notes", &[("gone.md", &gone), ("held.md", &held)])?;
    rig.add("notes", &folder)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    fs::remove_file(folder.join("gone.md"))?;
    sync(&engine, &[], Wait::Words)?;
    let shown = listed(&engine)?.into_iter().next().ok_or("the collection is shown")?;
    assert_eq!((shown.documents, shown.fault), (1, None));
    let reach = granted(&rig, "wide", &["notes"], Rights { sync: false })?;
    let Reply::Collections(veiled) = call_with(&engine, &Call::Collections, &reach, &Asker::default())? else {
        return Err("no collections".into());
    };
    Ok([shown.note, veiled.into_iter().next().and_then(|one| one.note)])
}

#[test]
fn a_listing_says_to_every_caller_that_values_of_removed_documents_may_still_be_counted() -> Tested {
    assert_eq!(aged(1_024)?, [Some(TOLD.to_owned()), Some(TOLD.to_owned())]);
    Ok(())
}

#[test]
fn a_listing_whose_removed_values_are_all_taken_off_says_nothing_of_them() -> Tested {
    assert_eq!(aged(1_023)?, [None, None]);
    Ok(())
}

#[test]
fn a_note_that_another_engine_words_itself_is_told_in_the_sentence_of_this_one() -> Tested {
    let rig = Rig::new()?;
    rig.configure(|config| {
        let remote = Remote {
            address: "127.0.0.1:9".to_owned(),
            token: Secret::new("peer"),
            collection: "shared".to_owned(),
            certificate: None,
        };
        config.collections.insert("team".to_owned(), Origin::Remote(remote));
    })?;
    let far = Scripted::new(|_, _| {
        let worded = Some("see the file store/seg/0.lex on our disk".to_owned());
        Ok(Reply::Collections(vec![Described { name: "shared".to_owned(), note: worded, ..Described::default() }]))
    });
    let engine = rig.engine_with(far)?;
    let shown = listed(&engine)?.into_iter().find(|one| one.name == "team").ok_or("the collection is shown")?;
    assert_eq!((shown.note.as_deref(), shown.fault), (Some(TOLD), None));
    Ok(())
}
