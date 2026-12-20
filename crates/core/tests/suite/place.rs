use sift_core::place::{Place, PlaceKind, read, write};
use sift_core::wire::{Damaged, Reader, Writer};

#[test]
fn a_place_names_its_kind_label_and_number() {
    let places = [
        (Place::Page(12), PlaceKind::Page, "p12", Some(12)),
        (Place::Slide(3), PlaceKind::Slide, "s3", Some(3)),
        (Place::Sheet("Sales".to_owned()), PlaceKind::Sheet, "sheet/Sales", None),
    ];
    for (place, kind, label, number) in places {
        assert_eq!((place.kind(), place.label(), place.number()), (kind, label.to_owned(), number));
    }
}

#[test]
fn a_place_survives_the_wire_codec_and_an_unknown_tag_is_damaged() {
    for place in [None, Some(Place::Page(1)), Some(Place::Slide(2)), Some(Place::Sheet("Costs".to_owned()))] {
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
