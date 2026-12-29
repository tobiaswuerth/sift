use std::path::Path;

use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::wire::Writer;
use sift_store::container::{Container, Tagged, packed};
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::holds::{Holds, NewHold, recounted};
use sift_store::manifest::{HeldLayer, Layered, Manifest, held_name};
use sift_store::pages::PageNeeds;
use sift_store::readings::PictureReading;
use sift_testkit::held::{put_holds, to_draw};
use sift_testkit::pages::{PageRows, asked, read_step, unopened};
use sift_testkit::seeded::Seeded;

use crate::forged_pages::{broken, forged_reading, read_forged};
use crate::hostile::{damaged, hostile, mutated};
use crate::layering::{Tested, content};
use crate::page_layers::{FOLDER, Shelf};
use crate::picture_readings::folded_with;
use crate::rack::{HeldRows, Rack, described, picture, scan};

const ROUNDS: u64 = 600;
const TAGS: [&str; 13] = [
    "counts",
    "paths",
    "path-blocks",
    "holders",
    "holder-blocks",
    "documents",
    "document-blocks",
    "listed",
    "listed-blocks",
    "pictures",
    "picture-blocks",
    "texts",
    "sieve",
];

fn torn() -> Failure {
    Failure::Damaged(Path::new(FOLDER).join(held_name(1)))
}

fn opened(shelf: &Shelf, bytes: &[u8]) -> Result<Holds, Failure> {
    let path = Path::new(FOLDER).join(held_name(1));
    shelf.files.write(&path, bytes)?;
    let layer = Layered { id: 1, imprint: Container::open(shelf.io(), &path)?.imprint() };
    let holds = vec![HeldLayer { layer, standing: 60 }];
    Holds::open(shelf.io(), Path::new(FOLDER), &Manifest { holds, ..Manifest::default() }, &Holds::default())
}

fn observed(bytes: &[u8]) -> Result<HeldRows, Failure> {
    let shelf = Shelf::new();
    let holds = opened(&shelf, bytes)?;
    let mut rows = HeldRows::default();
    for number in 0..32 {
        let Some(held) = holds.get(shelf.io(), &scan(number))? else { continue };
        rows.paths.insert(held.path.clone(), held);
    }
    for version in (0..32).map(content) {
        let Some(document) = holds.document(shelf.io(), &version)? else { continue };
        let Some(pages) = holds.pages(shelf.io(), &version)? else { continue };
        let Some(converted) = holds.converted(shelf.io(), &version, unopened)? else { continue };
        rows.documents.insert(version, NewHold { document, pages, converted });
    }
    put_holds(&shelf.files, Path::new(FOLDER), 2, shelf.deadline, |writer| holds.fold(shelf.io(), 0, writer))?;
    recounted(shelf.io(), holds)?;
    Ok(rows)
}

fn pristine() -> Result<Vec<u8>, Failure> {
    let mut rack = Rack::new();
    let version = |number: u64| described(number, &[number, number / 2, 7]);
    let documents: Vec<_> =
        (0..30).map(|number| if number % 3 == 0 { to_draw(version(number)) } else { version(number) }).collect();
    let held: Vec<(u64, u64)> = (0..30).map(|number| (number, number)).collect();
    rack.hold(&held, &documents)?;
    let id = rack.fold(0)?.id;
    rack.shelf.io().whole(&Path::new(FOLDER).join(held_name(id)))
}

#[test]
fn hostile_layers_of_held_documents_are_refused_as_damaged() -> Tested {
    let (mut random, pristine) = (Seeded::new(0x0733), pristine()?);
    let expected = observed(&pristine)?;
    assert_eq!((expected.paths.len(), expected.documents.len()), (30, 30));
    let unrefused = |_: &u64| !damaged(&observed(&hostile(&mut random, &pristine)), &expected);
    assert_eq!((0..ROUNDS).filter(unrefused).collect::<Vec<_>>(), Vec::<u64>::new());
    Ok(())
}

#[test]
fn layers_of_held_documents_of_forged_sections_are_read_or_refused_as_damaged() -> Tested {
    let (mut random, shelf) = (Seeded::new(0x0734), Shelf::new());
    let path = Path::new(FOLDER).join(held_name(1));
    shelf.files.write(&path, &pristine()?)?;
    let container = Container::open(shelf.io(), &path)?;
    let sections: Vec<Vec<u8>> =
        TAGS.iter().map(|tag| container.whole(shelf.io(), tag)).collect::<Result<_, Failure>>()?;
    let mut violations = Vec::new();
    for round in 0..ROUNDS {
        let changed: Vec<Vec<u8>> = sections
            .iter()
            .map(|section| if random.below(4) == 0 { mutated(&mut random, section) } else { section.clone() })
            .collect();
        let forged: Vec<Tagged<'_>> = TAGS.iter().zip(&changed).map(|(tag, bytes)| Tagged { tag, bytes }).collect();
        if !matches!(observed(&packed(&forged).bytes), Ok(_) | Err(Failure::Damaged(_))) {
            violations.push(round);
        }
    }
    assert_eq!(violations, Vec::<u64>::new());
    Ok(())
}

fn written(parts: impl FnOnce(&mut Writer)) -> Vec<u8> {
    let mut writer = Writer::default();
    parts(&mut writer);
    writer.finish()
}

struct ForgedRow {
    key: Vec<u8>,
    rest: Vec<u8>,
}

#[derive(Clone)]
struct Forgery {
    paths: Vec<Vec<u64>>,
    path_kind: u8,
    described: Option<u64>,
    described_as: u8,
    longest: u64,
    pages: u64,
    converted: u8,
    area: [u8; 4],
    cause: u8,
    drawn: u8,
}

fn sound() -> Forgery {
    Forgery {
        paths: vec![vec![1]],
        path_kind: 1,
        described: Some(1),
        described_as: 1,
        longest: 1540,
        pages: 1,
        converted: 1,
        area: [0, 0, 128, 128],
        cause: 1,
        drawn: 1,
    }
}

fn table(blocks: &[Vec<ForgedRow>]) -> [Vec<u8>; 2] {
    let (mut rows, mut heads) = (Vec::new(), Vec::new());
    for block in blocks {
        let bytes: Vec<u8> = block.iter().flat_map(|row| [row.key.as_slice(), &row.rest].concat()).collect();
        heads.extend(block.first().map_or_default(|row| row.key.clone()));
        heads.extend(written(|writer| writer.number(wide(bytes.len()))));
        rows.extend(bytes);
    }
    [rows, heads]
}

fn index(hash: ContentHash) -> [Vec<u8>; 2] {
    let rows = written(|writer| {
        writer.raw(hash.bytes());
        writer.number(0);
    });
    let heads = written(|writer| {
        writer.number(1);
        writer.raw(hash.bytes());
        writer.number(0);
        writer.number(wide(rows.len()));
    });
    [rows, heads]
}

fn forged(forgery: &Forgery) -> Vec<u8> {
    let path = |number: &u64| ForgedRow {
        key: written(|writer| writer.text(&scan(*number))),
        rest: written(|writer| {
            writer.byte(forgery.path_kind);
            writer.number(9);
            writer.number(4);
            writer.raw(content(1).bytes());
        }),
    };
    let paths: Vec<Vec<ForgedRow>> = forgery.paths.iter().map(|block| block.iter().map(path).collect()).collect();
    let document = |number: u64| ForgedRow {
        key: content(number).bytes().to_vec(),
        rest: written(|writer| {
            writer.text("pdf");
            writer.number(3);
            writer.byte(forgery.described_as);
            writer.number(1);
            writer.raw(content(9).bytes());
            writer.number(forgery.longest);
            writer.number(forgery.pages);
            writer.byte(forgery.converted);
            writer.number(0);
            writer.number(4);
        }),
    };
    let documents: Vec<Vec<ForgedRow>> = forgery.described.iter().map(|number| vec![document(*number)]).collect();
    let page = ForgedRow {
        key: written(|writer| {
            writer.raw(content(1).bytes());
            writer.number(1);
            writer.number(0);
        }),
        rest: written(|writer| {
            writer.raw(&forgery.area);
            writer.byte(forgery.cause);
            writer.number(0);
            writer.byte(forgery.drawn);
            writer.raw(picture(1).bytes());
        }),
    };
    let counts = written(|writer| [wide(paths.len()), 0, 1, 1].iter().for_each(|count| writer.number(*count)));
    let tables = [table(&paths), index(content(1)), table(&documents), table(&[vec![page]])];
    let tables = tables.into_iter().chain([index(picture(1))]).flatten();
    let sections: Vec<Vec<u8>> =
        std::iter::once(counts).chain(tables).chain([b"text".to_vec(), [u8::MAX; 8].to_vec()]).collect();
    packed(&TAGS.iter().zip(&sections).map(|(tag, bytes)| Tagged { tag, bytes }).collect::<Vec<Tagged<'_>>>()).bytes
}

fn first_picture(forgery: &Forgery) -> Result<Option<ContentHash>, Failure> {
    let shelf = Shelf::new();
    let pages = opened(&shelf, &forged(forgery))?.pages(shelf.io(), &content(1))?;
    Ok(pages.and_then(|pages| pages.listed.first()?.picture().copied()))
}

#[test]
fn a_held_document_that_says_what_none_can_say_is_damaged() -> Tested {
    assert_eq!(first_picture(&sound())?, Some(picture(1)));
    let lies = [
        Forgery { path_kind: 3, ..sound() },
        Forgery { described_as: 3, ..sound() },
        Forgery { converted: 2, ..sound() },
        Forgery { longest: u64::from(u16::MAX) + 1, ..sound() },
        Forgery { area: [9, 0, 8, 64], ..sound() },
        Forgery { cause: 9, ..sound() },
        Forgery { drawn: 9, ..sound() },
    ];
    for (number, forgery) in (0..).zip(&lies) {
        assert_eq!(first_picture(forgery), Err(torn()), "{number}");
    }
    Ok(())
}

#[test]
fn a_held_document_that_counts_other_pages_than_it_lists_is_damaged() {
    for pages in [0, 2] {
        assert_eq!(first_picture(&Forgery { pages, ..sound() }), Err(torn()), "{pages} pages counted, one listed");
    }
}

#[test]
fn a_listed_page_of_a_document_that_its_layer_does_not_describe_is_damaged() -> Tested {
    let kept = |forgery: &Forgery| {
        let shelf = Shelf::new();
        let holds = opened(&shelf, &forged(forgery))?;
        let mut rows = PageRows::default();
        rows.read(read_step(asked(picture(1)), sift_store::readings::ReadingStep::Outline, b"read"));
        let pages = shelf.open(&[shelf.put(1, &rows)?])?;
        let mut needs = PageNeeds { carried: &mut |_| Ok(false), holds: &holds };
        let folded = folded_with(&shelf, &pages, 0, 2, &mut needs)?;
        Ok::<Vec<u64>, Failure>(shelf.open(&[folded])?.rows())
    };
    assert_eq!(kept(&sound())?, [1]);
    assert_eq!(kept(&Forgery { described: None, ..sound() }), Err(torn()));
    assert_eq!(kept(&Forgery { described: Some(2), ..sound() }), Err(torn()));
    Ok(())
}

#[test]
fn rows_that_pass_the_first_of_the_next_block_are_damaged() -> Tested {
    let walked = |paths: &[&[u64]]| {
        let shelf = Shelf::new();
        let paths = paths.iter().map(|block| block.to_vec()).collect();
        let (holds, mut seen) = (opened(&shelf, &forged(&Forgery { paths, ..sound() }))?, Vec::new());
        holds.paths(shelf.io(), &mut |held| {
            seen.push(held.path);
            Ok(true)
        })?;
        Ok::<Vec<String>, Failure>(seen)
    };
    assert_eq!(walked(&[&[1, 2], &[3, 4]])?, [1, 2, 3, 4].map(scan));
    for paths in [&[&[1, 4][..], &[3, 5]][..], &[&[1, 3], &[3, 4]]] {
        assert_eq!(walked(paths), Err(torn()), "{paths:?}");
    }
    Ok(())
}

fn reading(step: &[u8], outcome: &[u8]) -> Result<Vec<PictureReading>, Failure> {
    let wanted = asked(picture(1));
    let key = |writer: &mut Writer| {
        writer.raw(wanted.picture.bytes());
        writer.raw(wanted.readers.bytes());
        writer.raw(step);
    };
    let forged = forged_reading(key, |writer| {
        writer.raw(outcome);
        writer.number(0);
        writer.number(4);
    });
    read_forged(&forged, &wanted)
}

#[test]
fn a_step_of_an_unknown_kind_or_read_to_an_unknown_end_is_damaged() -> Tested {
    let whole = reading(&[1, 5], &[0, 1])?;
    assert_eq!(whole.iter().map(|reading| reading.packed.as_slice()).collect::<Vec<&[u8]>>(), [b"text"]);
    let past = written(|writer| {
        writer.byte(2);
        writer.number(1 << 32);
    });
    let lies: [(&[u8], &[u8]); 4] = [(&[3], &[0, 0]), (&[0], &[3, 0]), (&[0], &[0, 9]), (&past, &[0, 0])];
    for (number, (step, outcome)) in (0..).zip(lies) {
        assert_eq!(reading(step, outcome), Err(broken()), "{number}");
    }
    Ok(())
}
