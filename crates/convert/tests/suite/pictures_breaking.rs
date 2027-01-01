use std::io::Cursor;

use sift_convert::serve_with;
use sift_core::page::{PageToRead, ReadingCause};
use sift_proto::converting::{Message, Sent, Ticket};
use sift_proto::stream::send;

use crate::office::Tested;
use crate::parse::Stuffed;
use crate::pdf_kit::{real_library, undrawn, wanted};
use crate::picture_kit::{TiffPage, answers, gray_page, inner_picture, picture, seen, tag, tiff_of, unhexed};
use crate::picture_samples::PROGRESSIVE_JPEG;
use crate::zipped::{archive, refused};

const BROKE_DRAWING: &str = "the reader broke on this file and left it out: the work broke off: assertion failed: \
                             input.len() * 2 <= scratch_space.len()";
const BROKE_READING: &str =
    "the reader broke on this file and left it out: the work broke off: attempt to multiply with overflow";
const FRAME: [u8; 2] = [0xff, 0xc2];

fn breaking_jpeg() -> Tested<Vec<u8>> {
    let mut bytes = unhexed(PROGRESSIVE_JPEG)?;
    let frame = bytes.windows(2).position(|pair| pair == FRAME).ok_or("a frame")?;
    let head = bytes.get_mut(frame..frame.saturating_add(19)).ok_or("a whole frame")?;
    let [.., high, low, wide, narrow, _, _, one, _, _, two, _, _, three, _] = head else { return Err("a head".into()) };
    [*high, *low, *wide, *narrow, *one, *two, *three] = [0, 1, 0, 1, 0x11, 0x11, 0x22];
    Ok(bytes)
}

fn breaking_page() -> Tested<TiffPage> {
    let tags = [(257, u32::MAX), (278, 1), (277, 3), (284, 2)];
    gray_page(1, 1, tags.iter().map(|(number, value)| tag(*number, &[*value])).collect())
}

fn breaking_tiff() -> Tested<Vec<u8>> {
    tiff_of(&[breaking_page()?])
}

#[test]
fn a_picture_that_breaks_its_decoder_is_refused_alone_and_the_worker_goes_on() -> Tested<()> {
    let told = answers("a.jpg", breaking_jpeg()?, &[1, 2], 20)?;
    assert_eq!(told, [undrawn(1, BROKE_DRAWING), undrawn(2, "holds no page of that number: sync again")]);
    assert_eq!(picture("a.jpg", unhexed(PROGRESSIVE_JPEG)?, 20)?.width, 20);
    Ok(())
}

#[test]
fn a_page_that_breaks_its_decoder_leaves_the_pages_beside_it() -> Tested<()> {
    let jpeg = [(259, vec![7]), (262, vec![6]), (277, vec![3]), (258, vec![8; 3])];
    let tags = jpeg.iter().map(|(number, values)| tag(*number, values)).collect();
    let broken = TiffPage { strip: breaking_jpeg()?, ..gray_page(1, 1, tags)? };
    let told = answers("a.tif", tiff_of(&[broken, gray_page(2, 1, Vec::new())?])?, &[1, 2], 20)?;
    let [first, Message::Drawn { page, .. }] = told.as_slice() else { return Err(format!("{told:?}").into()) };
    assert_eq!((first, page.number, page.width), (&undrawn(1, BROKE_DRAWING), 2, 2));
    Ok(())
}

#[test]
fn a_page_whose_opening_breaks_the_decoder_costs_only_itself() -> Tested<()> {
    let told = answers("a.tif", tiff_of(&[breaking_page()?, gray_page(2, 1, Vec::new())?])?, &[1, 2], 20)?;
    let [first, Message::Drawn { page, .. }] = told.as_slice() else { return Err(format!("{told:?}").into()) };
    assert_eq!((first, page.number, page.width), (&undrawn(1, BROKE_READING), 2, 2));
    Ok(())
}

#[test]
fn the_pages_beside_one_whose_opening_breaks_the_decoder_are_read() -> Tested<()> {
    let sound = || gray_page(2, 1, Vec::new());
    let read = seen("a.tif", tiff_of(&[sound()?, breaking_page()?, sound()?])?)?;
    let [only] = read.as_slice() else { return Err(format!("{read:?}").into()) };
    let whole = |number| PageToRead::whole(number, ReadingCause::Wordless);
    assert_eq!(only.to_read, [whole(1), whole(3)]);
    Ok(())
}

#[test]
fn a_file_of_an_archive_that_breaks_its_reader_leaves_the_files_beside_it() -> Tested<()> {
    let sound = tiff_of(&[gray_page(2, 1, Vec::new())?])?;
    let read = seen("pack.zip", archive(&[("a.tif", &breaking_tiff()?), ("b.tif", &sound)])?)?;
    let [_, inner @ ..] = read.as_slice() else { return Err("an archive".into()) };
    assert_eq!(inner, [refused("a.tif", BROKE_READING), inner_picture("b.tif", &sound)]);
    Ok(())
}

#[test]
fn no_further_page_is_drawn_once_an_answer_cannot_be_sent() -> Tested<()> {
    let pages = tiff_of(&[gray_page(1, 1, Vec::new())?, gray_page(1, 1, Vec::new())?])?;
    for (name, bytes) in [("a.jpg", unhexed(PROGRESSIVE_JPEG)?), ("a.tif", pages)] {
        for (asked, refused) in [([1, 2], 1), ([2, 9], 1), ([2, 9], 2)] {
            let call = Ticket { id: 7, urgent: false, budget_ms: 0 };
            let sent = Sent::Bytes(bytes.clone());
            let mut wire = Vec::new();
            send(&mut wire, &Message::Draw { call, name: name.to_owned(), sent, wanted: wanted("", &asked, 40) })?;
            let mut to = Stuffed { writes: 0, refused };
            let ended = serve_with(&mut Cursor::new(wire), &mut to, &mut real_library()).err().ok_or("an error")?;
            assert_eq!((ended.to_string().as_str(), to.writes), ("the pipe is closed", refused), "{name} {asked:?}");
        }
    }
    Ok(())
}
