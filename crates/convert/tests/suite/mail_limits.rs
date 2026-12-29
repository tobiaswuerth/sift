use std::fs::File;

use sift_proto::converting::Sent;

use crate::mail_build::attached;
use crate::mail_build::eml;
use crate::mail_build::forwarded;
use crate::mail_build::headed;
use crate::mail_build::mixed;
use crate::mail_build::read_mail;
use crate::msg_build::chained;
use crate::msg_build::single;
use crate::msg_build::single_damaged;
use crate::office::Tested;
use crate::office::read_sent;
use crate::zipped::archive;
use crate::zipped::packed;
use crate::zipped::read;
use crate::zipped::refusal;
use crate::zipped_hostile::first_at;
use crate::zipped_hostile::patched;

const TOO_MANY: &str = "holds more files than are read at once: unpack it";
const WHOLE_LIMIT: u64 = 64 << 20;
const FULL: usize = 4094;

fn crowd(count: usize, last: &str, bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut entries: Vec<(String, Vec<u8>)> =
        (0..count).map(|index| (format!("n{index:04}.txt"), b"x".to_vec())).collect();
    entries.push((last.to_owned(), bytes.to_vec()));
    entries
}

fn borrowed(entries: &[(String, Vec<u8>)]) -> Vec<(&str, &[u8])> {
    entries.iter().map(|(name, body)| (name.as_str(), body.as_slice())).collect()
}

fn crowded(count: usize, last: &str, bytes: &[u8]) -> Tested<Vec<u8>> {
    archive(&borrowed(&crowd(count, last, bytes)))
}

fn mail_with(parts: &[String]) -> Vec<u8> {
    mixed("outer", &headed(&[]), "Outer words.", parts)
}

fn inner_note() -> Vec<u8> {
    eml(&headed(&[("Subject", "Inner note")]), "Inner words.\r\n")
}

#[test]
fn a_mail_that_makes_exactly_4096_readouts_is_read() -> Tested<()> {
    let mail = mail_with(&[attached("a.txt", "text/plain", b"x\n")]);
    let readouts = read(crowded(FULL - 1, "zz.eml", &mail)?)?;
    assert_eq!(readouts.len(), 4096);
    Ok(())
}

#[test]
fn a_text_attachment_beyond_the_readout_limit_refuses_the_whole_file() -> Tested<()> {
    let mail = mail_with(&[attached("a.txt", "text/plain", b"x\n")]);
    assert_eq!(refusal(crowded(FULL, "zz.eml", &mail)?)?, TOO_MANY);
    Ok(())
}

#[test]
fn a_zip_attachment_beyond_the_readout_limit_refuses_the_whole_file() -> Tested<()> {
    let inside = archive(&[("a.txt", b"x\n")])?;
    let mail = mail_with(&[attached("a.zip", "application/zip", &inside)]);
    assert_eq!(refusal(crowded(FULL, "zz.eml", &mail)?)?, TOO_MANY);
    Ok(())
}

#[test]
fn a_nested_message_beyond_the_readout_limit_refuses_the_whole_file() -> Tested<()> {
    let mail = mail_with(&[forwarded(Some("a.eml"), &inner_note())]);
    assert_eq!(refusal(crowded(FULL, "zz.eml", &mail)?)?, TOO_MANY);
    Ok(())
}

#[test]
fn a_damaged_attachment_beyond_the_readout_limit_refuses_the_whole_file() -> Tested<()> {
    let mail = mail_with(&[attached("bad.zip", "application/zip", b"damaged")]);
    assert_eq!(refusal(crowded(FULL, "zz.eml", &mail)?)?, TOO_MANY);
    Ok(())
}

#[test]
fn a_damaged_file_beyond_the_readout_limit_in_a_zip_refuses_the_whole_file() -> Tested<()> {
    assert_eq!(refusal(crowded(FULL + 1, "zz.docx", b"damaged")?)?, TOO_MANY);
    Ok(())
}

#[test]
fn an_entry_that_cannot_be_unpacked_beyond_the_readout_limit_refuses_the_whole_file() -> Tested<()> {
    let entries = crowd(FULL + 1, "zz.txt", b"hello world");
    let stored = packed(zip::CompressionMethod::Stored, &borrowed(&entries))?;
    let at = first_at(&stored, b"hello world")?;
    assert_eq!(refusal(patched(stored, at, b"jello world")?)?, TOO_MANY);
    Ok(())
}

#[test]
fn an_embedded_message_beyond_the_readout_limit_refuses_the_whole_file() -> Tested<()> {
    assert_eq!(refusal(crowded(FULL, "zz.msg", &single()?)?)?, TOO_MANY);
    Ok(())
}

#[test]
fn a_depth_refusal_beyond_the_readout_limit_refuses_the_whole_file() -> Tested<()> {
    assert_eq!(refusal(crowded(FULL - 1, "zz.msg", &chained()?)?)?, TOO_MANY);
    Ok(())
}

#[test]
fn a_damaged_embedded_message_beyond_the_readout_limit_refuses_the_whole_file() -> Tested<()> {
    assert_eq!(refusal(crowded(FULL, "zz.msg", &single_damaged()?)?)?, TOO_MANY);
    Ok(())
}

#[test]
fn files_larger_than_64_mib_named_by_path_are_refused_for_every_whole_file_kind() -> Tested<()> {
    let folder = tempfile::tempdir()?;
    let mut reasons = Vec::new();
    for name in ["huge.eml", "huge.msg", "huge.html"] {
        let path = folder.path().join(name);
        File::create(&path)?.set_len(WHOLE_LIMIT + 1)?;
        let sent = Sent::Path { path: path.to_string_lossy().into_owned(), size: WHOLE_LIMIT + 1 };
        reasons.push(read_sent(name, sent).err().ok_or("a refusal")?.to_string());
    }
    assert_eq!(reasons, vec!["is larger than 64 MiB: split the file"; 3]);
    Ok(())
}

#[test]
fn a_page_with_more_blocks_than_the_converter_returns_refuses_a_mail() -> Tested<()> {
    let page = "<p>x".repeat((1 << 18) + 1);
    let reason = read_mail(eml(&headed(&[("Content-Type", "text/html")]), &page)).err().ok_or("a refusal")?;
    assert_eq!(reason.to_string(), "the file holds more blocks than the converter returns");
    Ok(())
}
