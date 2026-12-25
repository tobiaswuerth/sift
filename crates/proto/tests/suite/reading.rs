use sift_core::hash::ContentHash;
use sift_core::page::{PageEnd, PageTask};
use sift_core::wire::{Damaged, Writer};
use sift_proto::message::{Message, Model, ModelWork, Timing};
use sift_proto::page::{MOST_PIXELS, Picture};
use sift_proto::reading::{MOST_PAGE_TEXT, MOST_PLACES, PageAtWork, PageMessage, PageText, ReadingPlaces};
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

const ROUNDS: u64 = 3000;
const PAGE: u8 = 17;
const LOOK: u8 = 0;
const SEEN: u8 = 1;
const ENDS: [PageEnd; 3] = [PageEnd::Whole, PageEnd::AtBound, PageEnd::InLoop];

fn decoded(message: &Message) -> Result<Message, Damaged> {
    Message::decode(&message.encode())
}

const fn seen(text: String, end: PageEnd) -> Message {
    Message::Page(PageMessage::Seen { id: 7, seen: PageText { text, end } })
}

fn alive(count: u32) -> Message {
    let pages = (0..count).map(|number| PageAtWork { id: u64::from(number), tokens: number }).collect();
    Message::Page(PageMessage::Alive { pages })
}

fn reader(count: u32, longest: u16) -> Message {
    Message::Ready(Model {
        front: ContentHash::of(b"front"),
        weights: ContentHash::of(b"weights"),
        width: 0,
        most_tokens: 8192,
        most_rows: 1,
        work: ModelWork::Reads(ReadingPlaces { count, longest }),
        device: "cpu".to_owned(),
        timing: Timing::default(),
    })
}

fn valid(seeded: &mut Seeded) -> Result<Message, Box<dyn std::error::Error>> {
    let (id, small) = (seeded.draw(), u32::try_from(seeded.below(4))?);
    Ok(Message::Page(match seeded.below(9) {
        0 | 1 => {
            let pixels = seeded.bytes(usize::try_from(small)?.saturating_add(1).saturating_mul(6));
            PageMessage::Look { id, task: PageTask::Page, picture: Picture::new(small.saturating_add(1), 2, pixels)? }
        }
        2 | 3 => {
            let end = ENDS.get(usize::try_from(seeded.below(3))?).copied().ok_or("an end")?;
            PageMessage::Seen { id, seen: PageText { text: seeded.words(u64::from(small)), end } }
        }
        4 | 5 => {
            PageMessage::Alive { pages: (0..small).map(|tokens| PageAtWork { id: seeded.draw(), tokens }).collect() }
        }
        6 | 7 => PageMessage::TakeBack { id },
        _ => PageMessage::Heard,
    }))
}

#[test]
fn every_message_about_a_page_survives_the_wire() -> Tested {
    let mut seeded = Seeded::new(0x7061_6765);
    for round in 0..200 {
        let message = valid(&mut seeded)?;
        assert_eq!(decoded(&message), Ok(message), "{round}");
    }
    for end in ENDS {
        assert_eq!(decoded(&seen("marl".to_owned(), end)), Ok(seen("marl".to_owned(), end)));
    }
    Ok(())
}

fn looked(sides: [u32; 2], length: usize) -> Result<Message, Damaged> {
    let mut writer = Writer::default();
    writer.byte(PAGE);
    writer.byte(LOOK);
    writer.number(7);
    writer.byte(0);
    for side in sides {
        writer.number(u64::from(side));
    }
    writer.bytes(&vec![9; length]);
    Message::decode(&writer.finish())
}

#[test]
fn a_picture_holds_three_bytes_for_each_pixel_and_is_refused_otherwise_on_both_ends() -> Tested {
    let whole = Picture::new(5, 7, vec![9; 105])?;
    assert_eq!((whole.width(), whole.height(), whole.pixels()), (5, 7, [9; 105].as_slice()));
    assert_eq!(
        looked([5, 7], 105),
        Ok(Message::Page(PageMessage::Look { id: 7, task: PageTask::Page, picture: whole }))
    );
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
    assert_eq!(
        looked([MOST_PIXELS, 1], bytes),
        Ok(Message::Page(PageMessage::Look { id: 7, task: PageTask::Page, picture: whole }))
    );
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
    assert_eq!((most, decoded(&whole)), (262_144, Ok(whole)));
    assert_eq!(decoded(&seen("m".repeat(most + 1), PageEnd::AtBound)), Err(Damaged));
    Ok(())
}

#[test]
fn a_sign_of_life_names_as_many_pages_as_there_can_be_places_and_no_more() {
    assert_eq!((MOST_PLACES, decoded(&alive(64))), (64, Ok(alive(64))));
    assert_eq!(decoded(&alive(65)), Err(Damaged));
}

#[test]
fn a_reading_model_names_its_places_and_its_longest_side_within_their_bounds() {
    for (count, longest) in [(1, 1), (64, u16::MAX)] {
        assert_eq!(decoded(&reader(count, longest)), Ok(reader(count, longest)));
    }
    for (count, longest) in [(0, 1540), (65, 1540), (4, 0)] {
        assert_eq!(decoded(&reader(count, longest)), Err(Damaged), "{count} {longest}");
    }
}

#[test]
fn a_greeting_carries_the_allowance_of_gpu_memory_or_none() {
    let hello = |allowance| Message::Hello { version: 7, token: "s3cret".to_owned(), allowance };
    for allowance in [None, Some(0), Some(u64::MAX)] {
        assert_eq!(decoded(&hello(allowance)), Ok(hello(allowance)));
    }
    let mut odd = hello(None).encode();
    if let Some(flag) = odd.last_mut() {
        *flag = 2;
    }
    assert_eq!(Message::decode(&odd), Err(Damaged));
}

#[test]
fn an_unknown_kind_task_or_end_is_refused() {
    let known = |bytes: &[u8]| Message::decode(bytes).is_ok();
    let taking = |kind: u8| [PAGE, kind, 7];
    assert_eq!((known(&taking(3)), known(&taking(4))), (true, false));
    let ending = |end: u8| [PAGE, SEEN, 7, end, 0];
    assert_eq!((known(&ending(2)), known(&ending(3))), (true, false));
    let asking = |task: u8| [PAGE, LOOK, 7, task, 1, 1, 3, 9, 9, 9];
    assert_eq!([0, 1, 2].map(|task| known(&asking(task))), [true, true, false]);
}

fn hostile(seeded: &mut Seeded) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    if seeded.below(3) == 0 {
        let kind = u8::try_from(seeded.below(6))?;
        let length = usize::try_from(seeded.below(40))?;
        return Ok([vec![PAGE, kind], seeded.bytes(length)].concat());
    }
    let mut bytes = valid(seeded)?.encode();
    let place = usize::try_from(seeded.below(u64::try_from(bytes.len())?))?;
    let change = u8::try_from(seeded.below(256))?;
    if let Some(byte) = bytes.get_mut(place) {
        *byte ^= change;
    }
    Ok(bytes)
}

fn within_bounds(message: &Message) -> bool {
    let Message::Page(about) = message else { return true };
    match about {
        PageMessage::Look { picture, .. } => {
            let pixels = u64::from(picture.width()).saturating_mul(u64::from(picture.height()));
            let bytes = u64::try_from(picture.pixels().len());
            (1..=u64::from(MOST_PIXELS)).contains(&pixels) && bytes == Ok(pixels.saturating_mul(3))
        }
        PageMessage::Seen { seen, .. } => u64::try_from(seen.text.len()).is_ok_and(|length| length <= MOST_PAGE_TEXT),
        PageMessage::Alive { pages } => u32::try_from(pages.len()).is_ok_and(|count| count <= MOST_PLACES),
        PageMessage::TakeBack { .. } | PageMessage::Heard => true,
    }
}

#[test]
fn hostile_messages_about_pages_are_read_or_refused() -> Tested {
    let mut seeded = Seeded::new(0x51f8);
    let mut violations = Vec::new();
    let mut read = 0_u64;
    for round in 0..ROUNDS {
        let Ok(message) = Message::decode(&hostile(&mut seeded)?) else { continue };
        read += 1;
        if !within_bounds(&message) || decoded(&message).as_ref() != Ok(&message) {
            violations.push(round);
        }
    }
    assert_eq!(violations, Vec::<u64>::new());
    assert!(read > ROUNDS / 4 && read < ROUNDS, "{read} of {ROUNDS} were read");
    Ok(())
}
