use sift_core::hash::ContentHash;
use sift_proto::page::{PageToRead, ReadingCause};
use sift_proto::readout::{Body, Readout};
use sift_testkit::converter::nest;
use sift_testkit::kit::Kit;

use crate::nested::{Tested, inner, outer, pack, rig};

fn pictured(name: &str, bytes: &str) -> Readout {
    Readout {
        name: name.to_owned(),
        fields: Vec::new(),
        body: Body::Blocks(Vec::new()),
        to_read: vec![PageToRead { number: 1, cause: ReadingCause::Wordless }],
        source: Some(ContentHash::of(bytes.as_bytes())),
    }
}

fn content_of(kit: &Kit, path: &str) -> Tested<ContentHash> {
    let entry = kit.collection.snapshot().catalog().get(kit.collection.working(), path)?;
    Ok(*entry.ok_or("a row")?.state.content().ok_or("a content")?)
}

#[test]
fn two_pictures_of_one_archive_are_two_contents_and_the_same_picture_twice_is_one() -> Tested {
    let (fake, kit) = rig()?;
    let pictures = vec![pictured("a.png", "a quay"), pictured("b.png", "a crane"), pictured("c.png", "a quay")];
    pack(&fake, &kit, [vec![outer("granite outer")], pictures].concat());
    assert_eq!(kit.sync()?.added, 4);
    let [first, second, third] = ["a", "b", "c"].map(|name| content_of(&kit, &format!("pack.aa#{name}.png")));
    let first = first?;
    assert_ne!(first, second?);
    assert_eq!(first, third?);
    Ok(())
}

#[test]
fn the_pictures_of_two_mails_are_two_contents_unless_they_are_the_same_picture() -> Tested {
    let (fake, kit) = rig()?;
    for (mail, attached) in [("one.aa", "a quay"), ("three.aa", "a quay"), ("two.aa", "a crane")] {
        nest(&fake, mail, vec![outer("granite letter"), pictured("scan.png", attached)]);
        kit.tree.put(mail, &format!("the bytes of {mail}"));
    }
    assert_eq!(kit.sync()?.added, 6);
    let first = content_of(&kit, "one.aa#scan.png")?;
    assert_ne!(first, content_of(&kit, "two.aa#scan.png")?);
    assert_eq!(first, content_of(&kit, "three.aa#scan.png")?);
    Ok(())
}

#[test]
fn a_mail_in_an_archive_keeps_its_content_when_only_what_it_attaches_changes() -> Tested {
    let (fake, kit) = rig()?;
    let letter = inner("letter.eml", "basalt letter");
    pack(&fake, &kit, vec![outer("granite outer"), letter.clone(), pictured("letter.eml/scan.png", "a quay")]);
    kit.sync()?;
    let (mail, picture) = (content_of(&kit, "pack.aa#letter.eml")?, content_of(&kit, "pack.aa#letter.eml/scan.png")?);
    nest(&fake, "pack.aa", vec![outer("granite outer"), letter, pictured("letter.eml/scan.png", "a crane")]);
    kit.tree.put("pack.aa", "other bytes of the pack");
    let report = kit.sync()?;
    assert_eq!((report.added, report.changed, report.removed, report.unchanged, report.failures), (0, 2, 0, 1, 0));
    assert_eq!(content_of(&kit, "pack.aa#letter.eml")?, mail);
    assert_ne!(content_of(&kit, "pack.aa#letter.eml/scan.png")?, picture);
    Ok(())
}
