use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::markup::plain;
use sift_core::passages::Policy;
use sift_core::place::Place;
use sift_core::text::{Block, Kind};
use sift_index::lex::Marking;
use sift_index::lex::Row;
use sift_index::merge::{Target, merged};
use sift_index::rows::{Span, Touched};
use sift_index::segment::Derived;
use sift_store::container::{Container, Tagged, packed};
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::manifest::{Manifest, lex_name};
use sift_testkit::kit::drafted;

use crate::lexicon::row;
use crate::rig::{FOLDER, LEX_TAGS, Rig, SectionList, Tested};

const PLACE_TAGS: [&str; 2] = ["place-list", "place-rows"];

const fn touched(first: Option<Place>, last: Option<Place>) -> Touched {
    Touched { first, last }
}

fn sized(number: u32, first: Option<Place>, last: Option<Place>) -> Row {
    Row {
        span: Span {
            content: 0,
            first_line: number.saturating_add(1),
            last_line: number.saturating_add(1),
            from: 0,
            to: 5,
        },
        touched: touched(first, last),
        marked: false,
        ..row(0, 1, number, &[("alpha", 1)])
    }
}

fn sales() -> Place {
    Place::Sheet { name: "Sales".to_owned(), first: 2, last: 7 }
}

fn rows() -> Vec<Row> {
    let page = Place::Page(1);
    vec![sized(0, Some(page.clone()), Some(page)), sized(1, Some(sales()), Some(Place::Slide(3))), sized(2, None, None)]
}

#[test]
fn a_lexicon_holds_the_places_touched_beside_the_line_numbers() -> Tested {
    let rig = Rig::new();
    let io = rig.io();
    rig.lexed("places.lex", rows())?;
    let (table, _) = rig.opened("places.lex")?;
    let keyed = table.keyed(io, 0..3)?;
    assert_eq!(keyed.len(), 3);
    assert_eq!(
        keyed.first().map(|held| held.touched.clone()),
        Some(touched(Some(Place::Page(1)), Some(Place::Page(1))))
    );
    assert_eq!(keyed.get(1).map(|held| held.touched.clone()), Some(touched(Some(sales()), Some(Place::Slide(3)))));
    assert_eq!(keyed.get(2).map(|held| held.touched.clone()), Some(Touched::default()));
    assert_eq!(table.entry(io, 0)?.map(|held| held.touched), Some(touched(Some(Place::Page(1)), Some(Place::Page(1)))));
    assert_eq!(table.entry(io, 2)?.map(|held| held.touched), Some(Touched::default()));
    assert_eq!(table.entry(io, 3)?, None);
    Ok(())
}

fn sections(rig: &Rig, path: &str) -> Result<SectionList, Box<dyn std::error::Error>> {
    let io = rig.io();
    let container = Container::open(io, Path::new(path))?;
    let tags = LEX_TAGS.iter().chain(&PLACE_TAGS);
    let found = tags.map(|tag| Ok(((*tag).to_owned(), container.whole(io, tag)?)));
    Ok(found.collect::<Result<_, Failure>>()?)
}

fn written(rig: &Rig, path: &str, sections: &SectionList) -> Result<(), Failure> {
    let borrowed: Vec<Tagged<'_>> =
        sections.iter().map(|(tag, bytes)| Tagged { tag: tag.as_str(), bytes: bytes.as_slice() }).collect();
    rig.files.write(Path::new(path), &packed(&borrowed).bytes)
}

#[test]
fn a_damaged_place_table_is_refused_as_damaged() -> Tested {
    let rig = Rig::new();
    rig.lexed("sound.lex", rows())?;
    let sound = sections(&rig, "sound.lex")?;
    let without = |tag: &str| -> SectionList { sound.iter().filter(|(name, _)| name != tag).cloned().collect() };
    let with = |tag: &str, bytes: Vec<u8>| -> SectionList {
        sound
            .iter()
            .map(|(name, held)| (name.clone(), if name == tag { bytes.clone() } else { held.clone() }))
            .collect()
    };
    let rows_short = sound
        .iter()
        .find(|(tag, _)| tag == "place-rows")
        .map_or_else(Vec::new, |(_, bytes)| bytes.get(..bytes.len().saturating_sub(1)).unwrap_or_default().to_vec());
    let cases = [
        ("without list", without("place-list")),
        ("without rows", without("place-rows")),
        ("short rows", with("place-rows", rows_short)),
        ("unknown tag", with("place-list", vec![1, 9])),
        ("incomplete count", with("place-list", vec![0x80])),
        ("trailing byte", with("place-list", vec![0, 0])),
    ];
    for (case, broken) in cases {
        let path = format!("broken-{}.lex", case.replace(' ', "-"));
        written(&rig, &path, &broken)?;
        let opened = rig.opened(&path).err();
        assert_eq!(opened, Some(Failure::Damaged(PathBuf::from(&path))), "{case}");
    }
    let mut named = sound.iter().find(|(tag, _)| tag == "place-rows").map_or_else(Vec::new, |(_, bytes)| bytes.clone());
    named.first_chunk_mut::<8>().into_iter().for_each(|pair| pair.fill(99));
    written(&rig, "named.lex", &with("place-rows", named))?;
    let (table, _) = rig.opened("named.lex")?;
    let keyed = table.keyed(rig.io(), 0..3);
    assert_eq!(keyed.err(), Some(Failure::Damaged(PathBuf::from("named.lex"))));
    Ok(())
}

fn placed(text: &str, place: Place) -> Derived {
    let converted = plain(text).blocked(vec![Block {
        kind: Kind::Paragraph,
        first_line: 1,
        last_line: 1,
        place: Some(place),
        marked: false,
    }]);
    drafted(ContentHash::of(text.as_bytes()), converted, &[], Policy::STANDARD)
}

fn marked_placed(text: &str, place: Place, marking: Marking) -> Derived {
    let converted = plain(text).blocked(vec![Block {
        kind: Kind::Paragraph,
        first_line: 1,
        last_line: 1,
        place: Some(place),
        marked: marking == Marking::Marked,
    }]);
    drafted(ContentHash::of(text.as_bytes()), converted, &[], Policy::STANDARD)
}

#[test]
fn a_merge_keeps_the_marks_of_the_rows_it_moves() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let one = sift_index::segment::built(
        &collection,
        collection.fresh(),
        vec![
            marked_placed("alpha", Place::Page(1), Marking::Marked),
            marked_placed("beta", Place::Slide(2), Marking::Plain),
        ],
    )?;
    let two = sift_index::segment::built(
        &collection,
        collection.fresh(),
        vec![marked_placed("gamma", Place::Slide(3), Marking::Plain)],
    )?;
    let published = collection.turn().publish(Manifest { segments: vec![one, two], ..Manifest::default() })?;
    let parts: Vec<&sift_index::snapshot::Part> = published.parts().iter().collect();
    let into = Target { segment: collection.fresh(), vectors: collection.fresh() };
    let done = merged(&collection, &parts, into, &BTreeSet::new())?;
    let reopened = Rig::over(Arc::<sift_testkit::memory::Memory>::clone(&rig.files));
    let path = Path::new(FOLDER).join(lex_name(done.segment.id)).to_string_lossy().into_owned();
    let (table, _) = reopened.opened(&path)?;
    let keyed = table.keyed(reopened.io(), 0..done.segment.rows)?;
    let marks: Vec<bool> = keyed.iter().map(|row| row.marked).collect();
    assert_eq!(marks, [true, false, false]);
    assert_eq!(table.marked().count(), 1);
    assert!(table.marked().contains(0));
    assert!(!table.marked().contains(1));
    Ok(())
}

#[test]
fn a_merge_keeps_the_places_of_the_rows_it_moves() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let one = sift_index::segment::built(&collection, collection.fresh(), vec![placed("alpha", Place::Page(1))])?;
    let two = sift_index::segment::built(&collection, collection.fresh(), vec![placed("beta", Place::Slide(2))])?;
    let published = collection.turn().publish(Manifest { segments: vec![one, two], ..Manifest::default() })?;
    let parts: Vec<&sift_index::snapshot::Part> = published.parts().iter().collect();
    let into = Target { segment: collection.fresh(), vectors: collection.fresh() };
    let done = merged(&collection, &parts, into, &BTreeSet::new())?;
    let reopened = Rig::over(Arc::<sift_testkit::memory::Memory>::clone(&rig.files));
    let path = Path::new(FOLDER).join(lex_name(done.segment.id)).to_string_lossy().into_owned();
    let (table, _) = reopened.opened(&path)?;
    let keyed = table.keyed(reopened.io(), 0..done.segment.rows)?;
    let places: Vec<Touched> = keyed.into_iter().map(|held| held.touched).collect();
    assert_eq!(
        places,
        [touched(Some(Place::Page(1)), Some(Place::Page(1))), touched(Some(Place::Slide(2)), Some(Place::Slide(2)))]
    );
    Ok(())
}
