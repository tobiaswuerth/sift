use sift_core::hash::ContentHash;
use sift_proto::converting::Sent;
use sift_proto::readout::Readout;

use crate::mail_build::{attached, headed, mixed, read_outlook};
use crate::msg_build::{TOP_HEADER, standard_msg, texts};
use crate::office::{Tested, paragraph, read_sent, word};
use crate::picture_kit::unhexed;
use crate::picture_samples::PNG;
use crate::tarred_kit::{gzip, plain, read_as};
use crate::zipped::archive;

fn sources(readouts: &[Readout]) -> Vec<(&str, Option<ContentHash>)> {
    readouts.iter().map(|readout| (readout.name.as_str(), readout.source)).collect()
}

#[test]
fn a_file_inside_an_archive_is_told_by_its_own_bytes_unless_its_text_or_its_files_tell_it() -> Tested<()> {
    let picture = unhexed(PNG)?;
    let document = word(&paragraph("Harbor plan"))?;
    let mail = mixed("cut", &headed(&[]), "See the scan", &[attached("scan.png", "image/png", &picture)]);
    let inner = archive(&[("plan.docx", &document)])?;
    let entries: &[(&str, &[u8])] = &[
        ("bad.docx", b"damaged"),
        ("in.zip", &inner),
        ("letter.eml", &mail),
        ("note.md", b"Harbor note"),
        ("scan.png", &picture),
    ];
    let expected = [
        ("", None),
        ("bad.docx", None),
        ("in.zip", None),
        ("in.zip/plan.docx", Some(ContentHash::of(&document))),
        ("letter.eml", None),
        ("letter.eml/scan.png", Some(ContentHash::of(&picture))),
        ("note.md", None),
        ("scan.png", Some(ContentHash::of(&picture))),
    ];
    assert_eq!(sources(&read_sent("pack.zip", Sent::Bytes(archive(entries)?))?), expected);
    assert_eq!(sources(&read_as("pack.tar", plain(entries))?), expected);
    Ok(())
}

#[test]
fn a_file_in_a_gzip_or_an_outlook_message_is_told_by_its_own_bytes() -> Tested<()> {
    let picture = unhexed(PNG)?;
    let document = word(&paragraph("Harbor plan"))?;
    assert_eq!(
        sources(&read_as("plan.docx.gz", gzip(&document))?),
        [("", None), ("plan.docx", Some(ContentHash::of(&document)))]
    );
    let message = standard_msg("", TOP_HEADER).attachment("", 0, &texts("scan.png", &picture)).build()?;
    assert_eq!(sources(&read_outlook(message)?), [("", None), ("scan.png", Some(ContentHash::of(&picture)))]);
    Ok(())
}

#[test]
fn a_file_that_lies_in_no_other_names_no_bytes_since_the_caller_holds_them() -> Tested<()> {
    let picture = unhexed(PNG)?;
    let document = word(&paragraph("Harbor plan"))?;
    assert_eq!(sources(&read_sent("plan.docx", Sent::Bytes(document))?), [("", None)]);
    assert_eq!(sources(&read_sent("scan.png", Sent::Bytes(picture))?), [("", None)]);
    Ok(())
}
