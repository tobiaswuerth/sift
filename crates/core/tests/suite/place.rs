use sift_core::place::{Place, PlaceKind, read, write};
use sift_core::wire::{Damaged, Reader, Writer};

fn sheet(name: &str, first: u32, last: u32) -> Place {
    Place::Sheet { name: name.to_owned(), first, last }
}

#[test]
fn a_place_names_its_kind_label_and_number() {
    let places = [
        (Place::Page(12), PlaceKind::Page, "p12", Some(12)),
        (Place::Slide(3), PlaceKind::Slide, "s3", Some(3)),
        (sheet("Sales", 3, 9), PlaceKind::Sheet, "sheet/Sales/3-9", None),
    ];
    for (place, kind, label, number) in places {
        assert_eq!((place.kind(), place.label(), place.number()), (kind, label.to_owned(), number));
    }
}

#[test]
fn a_place_survives_the_wire_codec_and_an_unknown_tag_is_damaged() {
    for place in [None, Some(Place::Page(1)), Some(Place::Slide(2)), Some(sheet("Costs", 1, 64))] {
        let mut writer = Writer::default();
        write(&mut writer, place.as_ref());
        let bytes = writer.finish();
        let mut reader = Reader::new(&bytes);
        assert_eq!(read(&mut reader).ok(), Some(place));
        assert!(reader.is_empty());
    }
    for tag in [4_u8, 255] {
        let bytes = [tag];
        let mut reader = Reader::new(&bytes);
        assert_eq!(read(&mut reader), Err(Damaged));
    }
}

#[test]
fn a_sheet_place_whose_rows_begin_at_none_or_after_their_end_is_damaged() {
    for (first, last) in [(0_u64, 5_u64), (9, 3)] {
        let mut writer = Writer::default();
        writer.byte(3);
        writer.text("Costs");
        writer.number(first);
        writer.number(last);
        let bytes = writer.finish();
        assert_eq!(read(&mut Reader::new(&bytes)), Err(Damaged), "{first}-{last}");
    }
}

#[test]
fn a_sheet_place_covers_the_same_sheets_overlapping_rows_and_another_place_only_itself() {
    let held = sheet("Sales", 66, 129);
    assert!(sheet("Sales", 1, u32::MAX).covers(&held));
    assert!(sheet("Sales", 129, 200).covers(&held));
    assert!(sheet("Sales", 1, 66).covers(&held));
    assert!(!sheet("Sales", 1, 65).covers(&held));
    assert!(!sheet("Sales", 130, 193).covers(&held));
    assert!(!sheet("Costs", 66, 129).covers(&held));
    assert!(!sheet("Sales", 1, 9).covers(&Place::Page(1)));
    assert!(!Place::Page(1).covers(&held));
    assert!(Place::Page(4).covers(&Place::Page(4)));
    assert!(!Place::Page(4).covers(&Place::Slide(4)));
}
