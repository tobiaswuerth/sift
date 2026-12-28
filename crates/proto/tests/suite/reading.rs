use sift_core::page::PageEnd;
use sift_core::wire::{Damaged, Writer};
use sift_proto::calls::{AnswerWork, CallHead, CallWork, ModelAnswer, ModelCall};
use sift_proto::page::{MOST_PIXELS, Picture};
use sift_proto::reading::{MOST_PAGE_TEXT, PageText};
use sift_proto::wired::Wired;
use sift_proto::worker::{WorkerNews, WorkerOrder};
use sift_testkit::seeded::Seeded;

use crate::drawn::{answered, work};

type Tested = Result<(), Box<dyn std::error::Error>>;

const ROUNDS: u64 = 3000;
const CALL: u8 = 44;
const DESCRIBE: u8 = 4;
const PAGE_WORKS: [u64; 3] = [2, 3, 4];
const PAGE_ANSWERS: [u64; 2] = [2, 3];
const ENDS: [PageEnd; 3] = [PageEnd::Whole, PageEnd::AtBound, PageEnd::InLoop];

const fn asked(work: CallWork) -> WorkerOrder {
    WorkerOrder::Call(ModelCall { head: CallHead { id: 7, model: 2, search: false }, work })
}

const fn told(work: AnswerWork) -> WorkerNews {
    WorkerNews::Answer(ModelAnswer { id: 7, micros: 3, work })
}

fn seen(text: String, end: PageEnd) -> WorkerNews {
    told(AnswerWork::Written { texts: vec![PageText { text, end }] })
}

#[test]
fn every_message_about_a_page_survives_the_wire() {
    let mut seeded = Seeded::new(0x7061_6765);
    for round in 0..200_u64 {
        let kind = usize::try_from(round % 3).unwrap_or(0);
        let order = asked(work(&mut seeded, PAGE_WORKS.get(kind).copied().unwrap_or(2)));
        assert_eq!(WorkerOrder::decode(&order.encode()), Ok(order), "{round}");
        let answer = usize::try_from(round % 2).unwrap_or(0);
        let news = told(answered(&mut seeded, PAGE_ANSWERS.get(answer).copied().unwrap_or(2)));
        assert_eq!(WorkerNews::decode(&news.encode()), Ok(news), "{round}");
    }
    for end in ENDS {
        let news = seen("marl".to_owned(), end);
        assert_eq!(WorkerNews::decode(&news.encode()), Ok(news));
    }
}

fn looked(sides: [u32; 2], length: usize) -> Result<WorkerOrder, Damaged> {
    let mut writer = Writer::default();
    writer.byte(CALL);
    writer.number(7);
    writer.number(2);
    writer.byte(0);
    writer.byte(DESCRIBE);
    writer.number(1);
    for side in sides {
        writer.number(u64::from(side));
    }
    writer.bytes(&vec![9; length]);
    WorkerOrder::decode(&writer.finish())
}

#[test]
fn a_picture_holds_three_bytes_for_each_pixel_and_is_refused_otherwise_on_both_ends() -> Tested {
    let whole = Picture::new(5, 7, vec![9; 105])?;
    assert_eq!((whole.width(), whole.height(), whole.pixels()), (5, 7, [9; 105].as_slice()));
    assert_eq!(looked([5, 7], 105), Ok(asked(CallWork::Describe { crops: vec![whole] })));
    for (sides, length) in [([5, 7], 104), ([5, 7], 106), ([7, 7], 105), ([0, 7], 0), ([5, 0], 0)] {
        assert_eq!(Picture::new(sides[0], sides[1], vec![9; length]), Err(Damaged), "{sides:?} {length}");
        assert_eq!(looked(sides, length), Err(Damaged), "{sides:?} {length}");
    }
    Ok(())
}

#[test]
fn a_picture_of_the_most_pixels_is_taken_and_one_pixel_more_is_refused_on_both_ends() -> Tested {
    let bytes = usize::try_from(MOST_PIXELS)?.saturating_mul(3);
    let whole = Picture::new(MOST_PIXELS, 1, vec![9; bytes])?;
    assert_eq!(looked([MOST_PIXELS, 1], bytes), Ok(asked(CallWork::Describe { crops: vec![whole] })));
    let beyond = [MOST_PIXELS + 1, 1];
    assert_eq!(Picture::new(beyond[0], beyond[1], vec![9; bytes + 3]), Err(Damaged));
    assert_eq!(looked(beyond, bytes + 3), Err(Damaged));
    assert_eq!(looked([u32::MAX, u32::MAX], 3), Err(Damaged));
    Ok(())
}

#[test]
fn a_page_text_of_256_kib_is_read_and_one_byte_more_is_refused() -> Tested {
    let most = usize::try_from(MOST_PAGE_TEXT)?;
    let whole = seen("m".repeat(most), PageEnd::AtBound);
    assert_eq!((most, WorkerNews::decode(&whole.encode())), (262_144, Ok(whole)));
    let beyond = seen("m".repeat(most + 1), PageEnd::AtBound);
    assert_eq!(WorkerNews::decode(&beyond.encode()), Err(Damaged));
    Ok(())
}

#[test]
fn as_many_crops_and_texts_as_a_call_may_hold_are_read_and_one_more_is_refused() -> Tested {
    let small = Picture::new(1, 1, vec![0; 3])?;
    let written = PageText { text: String::new(), end: PageEnd::Whole };
    for (count, taken) in [(256, true), (257, false)] {
        let order = asked(CallWork::Describe { crops: vec![small.clone(); count] });
        let news = told(AnswerWork::Written { texts: vec![written.clone(); count] });
        assert_eq!(WorkerOrder::decode(&order.encode()).is_ok_and(|read| read == order), taken, "{count} crops");
        assert_eq!(WorkerNews::decode(&news.encode()).is_ok_and(|read| read == news), taken, "{count} texts");
    }
    for (count, taken) in [(64, true), (65, false)] {
        let order = asked(CallWork::Outline { pages: vec![small.clone(); count], lines: None });
        assert_eq!(WorkerOrder::decode(&order.encode()).is_ok_and(|read| read == order), taken, "{count} pages");
    }
    Ok(())
}

fn hostile(seeded: &mut Seeded) -> Vec<u8> {
    if seeded.below(3) == 0 {
        let tag = if seeded.below(2) == 0 { CALL } else { 64 };
        let length = usize::try_from(seeded.below(40)).unwrap_or(0);
        return [vec![tag], seeded.bytes(length)].concat();
    }
    let kind = usize::try_from(seeded.below(3)).unwrap_or(0);
    let mut bytes = if seeded.below(2) == 0 {
        asked(work(seeded, PAGE_WORKS.get(kind).copied().unwrap_or(2))).encode()
    } else {
        told(answered(seeded, PAGE_ANSWERS.get(kind % 2).copied().unwrap_or(2))).encode()
    };
    let place = usize::try_from(seeded.below(u64::try_from(bytes.len()).unwrap_or(1))).unwrap_or(0);
    let change = u8::try_from(seeded.below(256)).unwrap_or(0);
    if let Some(byte) = bytes.get_mut(place) {
        *byte ^= change;
    }
    bytes
}

fn assert_read_or_refused<M: Wired + PartialEq + std::fmt::Debug>(body: &[u8], round: u64) -> bool {
    let first = M::decode(body);
    let again = first.as_ref().ok().map(|message| M::decode(&message.encode()));
    let encoded = |read: &Result<M, Damaged>| read.as_ref().ok().map(Wired::encode);
    assert_eq!(again.as_ref().map(encoded), first.as_ref().ok().map(|message| Some(message.encode())), "{round}");
    first.is_ok()
}

#[test]
fn hostile_messages_about_pages_are_read_or_refused() {
    let mut seeded = Seeded::new(0x5157);
    let mut read = 0_u64;
    for round in 0..ROUNDS {
        let body = hostile(&mut seeded);
        let order = assert_read_or_refused::<WorkerOrder>(&body, round);
        let news = assert_read_or_refused::<WorkerNews>(&body, round);
        read += u64::from(order || news);
    }
    assert!((ROUNDS / 10..ROUNDS).contains(&read), "{read} were read");
}

#[test]
fn a_page_text_is_lettered_when_it_holds_a_letter_or_a_digit() {
    let lettered = |text: &str| PageText { text: text.to_owned(), end: PageEnd::Whole }.lettered();
    assert_eq!(["", " \n—|#", "7", "a", "ü"].map(lettered), [false, false, true, true, true]);
}
