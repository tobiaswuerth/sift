use sift_convert::Unfolding;
use sift_proto::converting::{Message, Sent, Ticket};
use sift_proto::inside::ReadTerms;
use sift_proto::readout::Readout;
use sift_testkit::converter::readouts_of;

use crate::mail_build::{attached, headed, mixed};
use crate::office::{Tested, answers_to, gathered, hear};
use crate::office_pictures::photograph;
use crate::pdf_kit::{real_library, told_back, wanted};
use crate::tarred_kit::{BLOCK, file, gzip, long_name, plain, tar};
use crate::zipped::{archive, listing, raw};

const PASSED_AT_ONCE: usize = 16 << 20;
const HEADS_AT_ONCE: usize = 1 << 15;
const MOST_TEXT: usize = 64 << 20;
const LONG_NAME: usize = 64 << 10;

struct Pack {
    name: &'static str,
    bytes: Vec<u8>,
}

fn answers(pack: &Pack, terms: ReadTerms) -> Tested<Vec<Message>> {
    answers_to(pack.name, Sent::Bytes(pack.bytes.clone()), terms)
}

fn damaged() -> Vec<u8> {
    let mut bytes = gzip(b"Alder");
    let at = bytes.len().saturating_sub(8);
    bytes.get_mut(at..).unwrap_or_default().iter_mut().take(1).for_each(|byte| *byte ^= 1);
    bytes
}

fn cut() -> Vec<u8> {
    let mut bytes = plain(&[("b.txt", b"Birch"), ("c.txt", b"Cedar")]);
    bytes.truncate(BLOCK * 3);
    bytes
}

fn packs() -> Tested<Vec<Pack>> {
    let (gone, torn, sound) = (damaged(), cut(), plain(&[("d.txt", b"Dogwood")]));
    let deep = archive(&[("a.txt.gz", &gone), ("in.tar", &torn), ("e.txt", b"Elder")])?;
    let entries: [(&str, &[u8]); 6] = [
        ("a.txt.gz", &gone),
        ("deep.zip", &deep),
        ("in.tar", &torn),
        ("in.tgz", &gzip(&torn)),
        ("ok.tar", &sound),
        ("z.txt", b"Zelkova"),
    ];
    let parts = entries.map(|(name, bytes)| attached(name, "application/octet-stream", bytes));
    Ok(vec![
        Pack { name: "pack.zip", bytes: archive(&entries)? },
        Pack { name: "pack.tar", bytes: plain(&entries) },
        Pack { name: "pack.tar.gz", bytes: gzip(&plain(&entries)) },
        Pack { name: "note.eml", bytes: mixed("cut", &headed(&[]), "Words", &parts) },
    ])
}

fn resumed(pack: &Pack, told: &[Message], heard: usize) -> Tested<Vec<Readout>> {
    let mut unfolding = Unfolding::default();
    for answer in told.iter().take(heard).cloned() {
        hear(&mut unfolding, answer)?;
    }
    let terms = unfolding.terms().clone();
    for answer in answers(pack, terms)? {
        hear(&mut unfolding, answer)?;
    }
    Ok(readouts_of(unfolding))
}

#[test]
fn a_read_that_pauses_where_a_turn_may_end_goes_on_and_tells_what_one_without_a_pause_tells() -> Tested<()> {
    for pack in packs()? {
        let told = answers(&pack, ReadTerms::default())?;
        let whole = gathered(told.clone())?;
        let mut stood = 0;
        for (heard, answer) in (1..).zip(&told) {
            let Message::Reading { place, .. } = answer else { continue };
            if place.depth() >= stood {
                assert_eq!(resumed(&pack, &told, heard)?, whole, "{} after {heard}: {answer:?}", pack.name);
            }
            stood = place.depth();
        }
    }
    Ok(())
}

fn signs(pack: &Pack) -> Tested<usize> {
    let told = answers(pack, ReadTerms::default())?;
    Ok(told.iter().filter(|answer| matches!(answer, Message::Reading { path, .. } if path.is_empty())).count())
}

fn assert_signs_over_a_film(size: usize, expected: usize) -> Tested<()> {
    let film = vec![0; size];
    let bytes = plain(&[("a.txt", b"Alder"), ("film.mkv", &film)]);
    assert_eq!(signs(&Pack { name: "pack.tar", bytes: bytes.clone() })?, expected, "{size}");
    assert_eq!(signs(&Pack { name: "pack.tar.gz", bytes: gzip(&bytes) })?, expected, "{size} in a gzip");
    Ok(())
}

#[test]
fn a_tar_that_passes_over_a_file_of_sixteen_mebibytes_gives_one_sign_of_life() -> Tested<()> {
    assert_signs_over_a_film(PASSED_AT_ONCE, 1)
}

#[test]
fn a_tar_that_passes_over_one_byte_more_than_sixteen_mebibytes_gives_two_signs_of_life() -> Tested<()> {
    assert_signs_over_a_film(PASSED_AT_ONCE + 1, 2)
}

#[test]
fn a_tar_that_passes_over_a_large_file_gives_a_sign_of_life_at_every_sixteen_mebibytes() -> Tested<()> {
    assert_signs_over_a_film(PASSED_AT_ONCE * 3, 3)
}

#[test]
fn a_tar_that_passes_over_one_byte_more_than_three_times_sixteen_mebibytes_gives_four_signs_of_life() -> Tested<()> {
    assert_signs_over_a_film(PASSED_AT_ONCE * 3 + 1, 4)
}

#[test]
fn what_lies_behind_the_end_of_a_tar_is_passed_over_with_signs_of_life_and_is_no_entry() -> Tested<()> {
    let film = vec![0; PASSED_AT_ONCE * 2];
    let mut trailed = plain(&[("a.txt", b"Alder")]);
    trailed.extend_from_slice(&film);
    let pack = Pack { name: "pack.tar", bytes: trailed };
    assert_eq!(signs(&pack)?, 3);
    let read = gathered(answers(&pack, ReadTerms::default())?)?;
    assert_eq!(read, [listing("", &["a.txt"]), raw("a.txt", b"Alder")]);
    Ok(())
}

#[test]
fn a_tar_that_passes_over_many_smaller_files_gives_a_sign_of_life_as_often() -> Tested<()> {
    let clip = vec![0; PASSED_AT_ONCE / 4];
    for (count, expected) in [(4, 1), (5, 2), (9, 3)] {
        let named: Vec<String> = (0..count).map(|number| format!("clip{number}.mkv")).collect();
        let entries: Vec<(&str, &[u8])> = named.iter().map(|name| (name.as_str(), clip.as_slice())).collect();
        let bytes = plain(&[&[("a.txt", b"Alder".as_slice())], entries.as_slice()].concat());
        assert_eq!(signs(&Pack { name: "pack.tar", bytes })?, expected, "{count}");
    }
    Ok(())
}

#[test]
fn a_tar_of_very_many_empty_files_gives_a_sign_of_life_after_every_32768_of_them() -> Tested<()> {
    let cases = [(HEADS_AT_ONCE - 1, 0), (HEADS_AT_ONCE, 1), (HEADS_AT_ONCE * 2 - 1, 1), (HEADS_AT_ONCE * 2, 2)];
    for (count, expected) in cases {
        let bytes = tar(&[file("x.bin", b"").repeat(count)]);
        assert_eq!(signs(&Pack { name: "pack.tar", bytes })?, expected, "{count}");
    }
    Ok(())
}

#[test]
fn a_picture_behind_large_files_of_a_tar_is_drawn_with_signs_of_life_on_the_way() -> Tested<()> {
    let film = vec![0; PASSED_AT_ONCE * 3];
    let bytes = plain(&[("film.mkv", &film), ("quay.bmp", &photograph()?)]);
    let call = Ticket { id: 7, urgent: false, budget_ms: 0 };
    let asked = Message::Draw {
        call,
        name: "pack.tar".to_owned(),
        sent: Sent::Bytes(bytes),
        wanted: wanted("quay.bmp", &[1], 100),
    };
    let told = told_back(&mut real_library(), &[asked])?;
    let (last, signs) = told.split_last().ok_or("answers")?;
    assert!(matches!(last, Message::Drawn { id: 7, .. }), "{last:?}");
    assert!(signs.len() >= 2 && signs.iter().all(|sign| matches!(sign, Message::Reading { id: 7, .. })), "{signs:?}");
    Ok(())
}

#[test]
fn a_tar_whose_names_are_too_long_together_for_one_list_is_read_on_to_its_end() -> Tested<()> {
    let named = |number: usize| {
        let name = format!("{number:04}{}", "n".repeat(LONG_NAME.saturating_sub(5)));
        [long_name(&name), plain(&[("n", b"")]).get(..BLOCK).unwrap_or_default().to_vec()].concat()
    };
    let count = MOST_TEXT.div_ceil(LONG_NAME).saturating_add(1);
    let members: Vec<Vec<u8>> = (0..count).map(named).collect();
    let mut bytes = tar(&members);
    bytes.truncate(members.concat().len());
    bytes.extend_from_slice(b"no header");
    let told = answers(&Pack { name: "pack.tar", bytes }, ReadTerms::default())?;
    let reason = "the file is not a readable archive: a header does not add up".to_owned();
    assert_eq!(told.last(), Some(&Message::Refused { id: 1, reason }));
    Ok(())
}
