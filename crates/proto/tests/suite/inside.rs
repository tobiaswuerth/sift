use sift_core::wire::{Damaged, Writer};
use sift_proto::converting::{Message, Sent, Ticket};
use sift_proto::inside::{InnerPlace, ReadTerms};
use sift_proto::readout::{Body, MOST_READ_NAME, Readout};
use sift_proto::wired::Wired;
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

pub(crate) fn place(steps: &[u32]) -> InnerPlace {
    steps.iter().fold(InnerPlace::default(), |place, step| place.inner(*step))
}

fn drawn_place(seeded: &mut Seeded) -> Result<InnerPlace, std::num::TryFromIntError> {
    let steps = (0..seeded.below(4)).map(|_| u32::try_from(seeded.below(3))).collect::<Result<Vec<u32>, _>>()?;
    Ok(place(&steps))
}

fn asked(terms: ReadTerms) -> Vec<u8> {
    let call = Ticket { id: 5, urgent: false, budget_ms: 9 };
    Message::Convert { call, name: "pack.zip".to_owned(), sent: Sent::Bytes(Vec::new()), terms }.encode()
}

fn whole(bytes: &[u8]) -> Result<bool, Damaged> {
    Message::decode(bytes).map(|message| message.encode() == bytes)
}

#[test]
fn a_call_that_goes_on_behind_a_place_passes_over_what_was_told_and_opens_what_encloses_it() {
    let after = place(&[3, 1]);
    let over = [&[0][..], &[2, 9], &[3, 0], &[3, 0, 5], &[3, 1]];
    let on = [&[][..], &[3], &[3, 1, 0], &[3, 2], &[4]];
    assert_eq!(over.map(|steps| place(steps).done_by(&after)), [true; 5]);
    assert_eq!(on.map(|steps| place(steps).done_by(&after)), [false; 5]);
    assert_eq!(over.map(|steps| place(steps).encloses(&after)), [false; 5]);
    assert_eq!(on.map(|steps| place(steps).encloses(&after)), [true, true, false, false, false]);
}

#[test]
fn a_call_from_the_beginning_passes_over_nothing_inside() {
    let whole = InnerPlace::default();
    assert_eq!((whole.depth(), place(&[7, 0]).depth()), (0, 2));
    assert_eq!([&[0][..], &[0, 0], &[9]].map(|steps| place(steps).done_by(&whole)), [false; 3]);
}

fn walked(under: &InnerPlace, after: &InnerPlace, told: &mut Vec<InnerPlace>) {
    for inner in (0..3).map(|step| under.inner(step)).filter(|inner| !inner.done_by(after)) {
        if !inner.encloses(after) {
            told.push(inner.clone());
        }
        if inner.depth() < 3 {
            walked(&inner, after, told);
        }
    }
}

#[test]
fn a_walk_that_stops_anywhere_and_goes_on_behind_tells_every_place_once() {
    let mut all = Vec::new();
    walked(&InnerPlace::default(), &InnerPlace::default(), &mut all);
    assert_eq!(all.len(), 39);
    for stop in &all {
        let mut later = Vec::new();
        walked(&InnerPlace::default(), stop, &mut later);
        let before = all.iter().take_while(|place| *place != stop).count();
        let below = all.iter().filter(|place| stop.encloses(place)).count();
        let rest: Vec<InnerPlace> = all.iter().skip(before + below + 1).cloned().collect();
        assert_eq!(later, rest, "behind {stop:?}");
    }
}

#[test]
fn random_terms_and_parts_survive_encoding_and_decoding() -> Tested {
    let mut seeded = Seeded::new(5770);
    for _ in 0..200 {
        let unread = (0..seeded.below(4)).map(|_| seeded.words(1)).collect();
        let terms = ReadTerms { after: drawn_place(&mut seeded)?, unread };
        assert_eq!(whole(&asked(terms)), Ok(true));
        let body = match seeded.below(3) {
            0 => Body::Raw(seeded.bytes(9)),
            1 => Body::Refused(seeded.words(3)),
            _ => Body::Unread(seeded.words(3)),
        };
        let readout = Readout { name: seeded.words(2), body, ..Readout::of(Vec::new()) };
        let part = Message::Part { id: seeded.draw(), place: drawn_place(&mut seeded)?, readout };
        assert_eq!(Message::decode(&part.encode()), Ok(part));
    }
    Ok(())
}

#[test]
fn a_call_goes_so_deep_and_names_so_many_families_and_no_more() -> Tested {
    let longest = "a".repeat(usize::try_from(MOST_READ_NAME)?);
    let deep = |steps: usize| ReadTerms { after: place(&vec![0; steps]), unread: Vec::new() };
    let without = |count: usize, name: &str| ReadTerms { unread: vec![name.to_owned(); count], ..ReadTerms::default() };
    assert_eq!([whole(&asked(deep(8))), whole(&asked(deep(9)))], [Ok(true), Err(Damaged)]);
    assert_eq!([whole(&asked(without(64, "web"))), whole(&asked(without(65, "web")))], [Ok(true), Err(Damaged)]);
    let named = [without(1, &longest), without(1, &format!("{longest}a"))];
    assert_eq!(named.map(|terms| whole(&asked(terms))), [Ok(true), Err(Damaged)]);
    Ok(())
}

#[test]
fn a_part_with_a_body_no_one_writes_is_damaged() {
    let mut writer = Writer::default();
    writer.byte(16);
    writer.number(1);
    writer.number(0);
    writer.text("a.txt");
    writer.number(0);
    writer.byte(9);
    assert_eq!(Message::decode(&writer.finish()), Err(Damaged));
}
