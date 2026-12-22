use std::collections::BTreeSet;
use std::sync::Arc;

use sift_convert::{Chooser, Converter};
use sift_testkit::converter::{ConverterFake, nest};
use sift_testkit::kit::Kit;

use crate::nested::{Tested, inner, outer};

fn switched(kit: &mut Kit, fake: &Arc<ConverterFake>, left_out: &[&str]) {
    let held = Arc::clone(fake);
    let inside: Arc<dyn Converter> = held;
    let unread: BTreeSet<String> = left_out.iter().map(|kind| (*kind).to_owned()).collect();
    let chooser: Arc<dyn Converter> = Arc::new(Chooser::new(inside, unread));
    kit.converter = Some(chooser);
}

fn kinds() -> Arc<ConverterFake> {
    let fake = Arc::new(ConverterFake::new());
    for (extension, name) in [("pdf", "pdf"), ("eml", "mail"), ("zip", "zip")] {
        fake.supporting(extension, name, 1);
    }
    nest(&fake, "holder.zip", Vec::new());
    fake
}

#[test]
fn a_switched_off_family_gives_no_document_and_no_failure_and_is_read_once_switched_on() -> Tested {
    let (fake, mut kit) = (kinds(), Kit::new()?);
    kit.tree.put("scan.pdf", "amber harbor");
    kit.tree.put("plain.txt", "cedar");
    switched(&mut kit, &fake, &["pdf"]);
    let off = kit.sync()?;
    assert_eq!((off.added, off.failures, kit.found("amber")?.len()), (1, 0, 0));
    switched(&mut kit, &fake, &[]);
    let on = kit.sync()?;
    assert_eq!((on.added, on.failures), (1, 0));
    assert_eq!(kit.found("amber")?, ["kit/scan.pdf:1-1"]);
    Ok(())
}

#[test]
fn a_family_switched_off_after_a_sync_removes_its_documents() -> Tested {
    let (fake, mut kit) = (kinds(), Kit::new()?);
    kit.tree.put("scan.pdf", "amber harbor");
    switched(&mut kit, &fake, &[]);
    assert_eq!(kit.sync()?.added, 1);
    switched(&mut kit, &fake, &["pdf"]);
    let off = kit.sync()?;
    assert_eq!((off.removed, off.failures, kit.found("amber")?.len()), (1, 0, 0));
    Ok(())
}

#[test]
fn a_file_of_a_switched_off_family_inside_a_holder_appears_once_switched_on_without_new_bytes() -> Tested {
    let (fake, mut kit) = (kinds(), Kit::new()?);
    let answer = vec![outer("granite"), inner("scan.pdf", "basalt"), inner("two", "quartz")];
    nest(&fake, "note.eml", answer);
    kit.tree.put("note.eml", "the bytes of the letter");
    switched(&mut kit, &fake, &["pdf"]);
    let off = kit.sync()?;
    assert_eq!((off.added, off.failures, kit.found("basalt")?.len()), (2, 0, 0));
    switched(&mut kit, &fake, &[]);
    let on = kit.sync()?;
    assert_eq!((on.added, on.failures), (1, 0));
    assert_eq!(kit.found("basalt")?, ["kit/note.eml#scan.pdf:1-1"]);
    Ok(())
}

#[test]
fn an_archive_attached_to_a_mail_and_what_it_holds_are_left_out_with_archives_off() -> Tested {
    let (fake, mut kit) = (kinds(), Kit::new()?);
    let answer = vec![outer("granite"), inner("pack.zip", "basalt"), inner("pack.zip/a.txt", "quartz")];
    nest(&fake, "note.eml", answer);
    kit.tree.put("note.eml", "the bytes of the letter");
    switched(&mut kit, &fake, &["zip"]);
    let off = kit.sync()?;
    assert_eq!((off.added, off.failures), (1, 0));
    assert_eq!((kit.found("granite")?.len(), kit.found("basalt")?.len(), kit.found("quartz")?.len()), (1, 0, 0));
    switched(&mut kit, &fake, &[]);
    assert_eq!(kit.sync()?.added, 2);
    Ok(())
}
