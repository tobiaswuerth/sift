use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::place::Place;
use sift_core::text::Kind;
use sift_core::time::Deadline;
use sift_core::wire::{Reader, Writer};
use sift_search::answer::{Learned, Lines, Refusal, Request};
use sift_search::read::{Excerpt, View, read};
use sift_search::search;
use sift_store::container::{Container, Packed, Tagged, packed};
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::manifest::{FORMAT, PRIOR, text_name};
use sift_store::publish::publish;
use sift_testkit::converter::{Converter, ConverterFake, Piece, script};
use sift_testkit::golden::assert_golden;
use sift_testkit::kit::Kit;
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

const TEXT_TAGS: [&str; 9] =
    ["counts", "contents", "frame-index", "frames", "marks", "fields", "by-hash", "hash-heads", "hash-sieve"];
const MOST_ADDRESS: u64 = 14;

fn text_piece(kind: Kind, text: &str, place: Option<Place>) -> Piece {
    Piece { kind, text: text.to_owned(), place, marked: false }
}

fn paged() -> Vec<Piece> {
    vec![
        text_piece(Kind::Heading(1), "# Report", Some(Place::Page(1))),
        text_piece(Kind::Paragraph, "alpha on the first page", Some(Place::Page(1))),
        text_piece(Kind::Heading(2), "## Second", Some(Place::Page(2))),
        text_piece(Kind::Paragraph, "beta on the second page", Some(Place::Page(2))),
    ]
}

fn slides() -> Vec<Piece> {
    vec![
        text_piece(Kind::Heading(1), "# Intro", Some(Place::Slide(1))),
        text_piece(Kind::Paragraph, "slide one opens", Some(Place::Slide(1))),
        text_piece(Kind::Heading(1), "# End", Some(Place::Slide(3))),
        text_piece(Kind::Paragraph, "slide three closes omega", Some(Place::Slide(3))),
    ]
}

fn sheets() -> Vec<Piece> {
    vec![
        text_piece(Kind::Heading(1), "# Sales", Some(Place::Sheet("Sales".to_owned()))),
        text_piece(Kind::Paragraph, "units sold alpha", Some(Place::Sheet("Sales".to_owned()))),
        text_piece(Kind::Heading(1), "# Costs", Some(Place::Sheet("Costs".to_owned()))),
        text_piece(Kind::Paragraph, "rent costs beta", Some(Place::Sheet("Costs".to_owned()))),
    ]
}

fn scanned() -> Vec<Piece> {
    vec![
        text_piece(Kind::Paragraph, "unheaded scanned page", Some(Place::Page(1))),
        text_piece(Kind::Paragraph, "second scanned page", Some(Place::Page(2))),
    ]
}

fn single() -> Vec<Piece> {
    vec![text_piece(Kind::Paragraph, "single page alpha", Some(Place::Page(1)))]
}

fn kit() -> Result<(Kit, Arc<ConverterFake>), Box<dyn std::error::Error>> {
    let fake = Arc::new(ConverterFake::new());
    fake.supporting("pdf", "paged", 1);
    fake.supporting("pptx", "slides", 1);
    fake.supporting("xlsx", "sheets", 1);
    script(&fake, "report.pdf", paged());
    script(&fake, "deck.pptx", slides());
    script(&fake, "book.xlsx", sheets());
    script(&fake, "scan.pdf", scanned());
    script(&fake, "one.pdf", single());
    let mut kit = Kit::new()?;
    let held: Arc<dyn Converter> = Arc::<ConverterFake>::clone(&fake);
    kit.converter = Some(held);
    kit.tree.put("report.pdf", "paged report");
    kit.tree.put("deck.pptx", "slides");
    kit.tree.put("book.xlsx", "workbook");
    kit.tree.put("scan.pdf", "scanned");
    kit.tree.put("one.pdf", "single");
    kit.tree.put("plain.md", "# Plain\n\nalpha plain");
    kit.tree.put("record.jsonl", "{\"id\": \"p1\", \"text\": \"alpha record\"}\n");
    let report = kit.sync()?;
    assert_eq!((report.failures, report.added), (0, 7), "{:?}", report.failed);
    Ok((kit, fake))
}

fn shaped(kit: &Kit, pointer: &str, shape: &View, size: usize) -> Result<Lines, Refusal> {
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    read(&kit.scopes(), pointer, Excerpt { shape, size, fields: &[] }, deadline)
}

fn shown_lines(kit: &Kit, pointer: &str, shape: &View) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    Ok(shaped(kit, pointer, shape, 100_000)?.text.lines().map(str::to_owned).collect())
}

#[test]
fn a_block_place_is_stored_in_the_index_and_a_hit_names_it_under() -> Tested {
    let (kit, _) = kit()?;
    let first = kit.search("first", 4_000)?;
    let first_hit = first.hits.first().ok_or("first hit")?;
    assert_eq!((first_hit.at.as_str(), first_hit.under.as_str()), ("kit/report.pdf:1-4", "p1 > Report"));
    assert_eq!(first_hit.text, "# Report\n\nalpha on the first page\n");
    let second = kit.search("second", 4_000)?;
    let second_hit = second.hits.first().ok_or("second hit")?;
    assert_eq!((second_hit.at.as_str(), second_hit.under.as_str()), ("kit/report.pdf:5-7", "p2 > Report > Second"));
    let slide = kit.search("omega", 4_000)?;
    let slide_hit = slide.hits.first().ok_or("slide hit")?;
    assert_eq!((slide_hit.at.as_str(), slide_hit.under.as_str()), ("kit/deck.pptx:5-7", "s3 > End"));
    let sheet = kit.search("rent", 4_000)?;
    let sheet_hit = sheet.hits.first().ok_or("sheet hit")?;
    assert_eq!((sheet_hit.at.as_str(), sheet_hit.under.as_str()), ("kit/book.xlsx:5-7", "sheet/Costs > Costs"));
    let scan = kit.search("scanned", 4_000)?;
    let scan_hit = scan.hits.first().ok_or("scan hit")?;
    assert_eq!((scan_hit.at.as_str(), scan_hit.under.as_str()), ("kit/scan.pdf:1-3", "p1"));
    Ok(())
}

#[test]
fn read_returns_a_place_by_lines_and_outline_lists_places() -> Tested {
    let (kit, _) = kit()?;
    let page = kit.read("kit/report.pdf#p2", 4_000)?;
    assert_eq!((page.at.as_str(), page.text.as_str()), ("kit/report.pdf:5-7", "## Second\n\nbeta on the second page"));
    let slide = kit.read("kit/deck.pptx#s3", 4_000)?;
    assert_eq!((slide.at.as_str(), slide.text.as_str()), ("kit/deck.pptx:5-7", "# End\n\nslide three closes omega"));
    let sheet = kit.read("kit/book.xlsx#sheet/Costs", 4_000)?;
    assert_eq!((sheet.at.as_str(), sheet.text.as_str()), ("kit/book.xlsx:5-7", "# Costs\n\nrent costs beta"));
    let scanned = kit.read("kit/scan.pdf#p2", 4_000)?;
    assert_eq!((scanned.at.as_str(), scanned.text.as_str()), ("kit/scan.pdf:3-3", "second scanned page"));
    let outline = shown_lines(&kit, "kit/report.pdf", &View::Outline)?;
    assert_eq!(outline, ["1-3 p1", "1-7 # Report", "5-7 p2", "5-7 ## Second"],);
    let page_outline = shown_lines(&kit, "kit/report.pdf#p2", &View::Outline)?;
    assert_eq!(page_outline, ["5-7 p2", "5-7 ## Second"]);
    Ok(())
}

#[test]
fn overlapping_spans_of_two_phrasings_widen_to_the_earlier_place() -> Tested {
    let (kit, _) = kit()?;
    let request = Request { queries: vec!["second".to_owned(), "page".to_owned()], ..Request::one("page", 4_000) };
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let answer = search(&kit.pool, &kit.scopes(), &request, deadline, &Learned::default())?;
    let hit = answer.hits.iter().find(|hit| hit.at.starts_with("kit/report.pdf:")).ok_or("report hit")?;
    assert_eq!((hit.at.as_str(), hit.under.as_str()), ("kit/report.pdf:1-7", "p1 > Report"));
    Ok(())
}

#[test]
fn a_document_without_places_answers_as_before_and_refuses_a_place() -> Tested {
    let (kit, _) = kit()?;
    let plain = kit.search("plain", 4_000)?;
    let hit = plain.hits.first().ok_or("plain hit")?;
    assert_eq!((hit.at.as_str(), hit.under.as_str()), ("kit/plain.md:1-3", "Plain"));
    assert_eq!(shown_lines(&kit, "kit/plain.md", &View::Outline)?, ["1-3 # Plain"]);
    let record = kit.read("kit/record.jsonl#p1", 4_000)?;
    assert_eq!((record.at.as_str(), record.text.as_str()), ("kit/record.jsonl#p1:1-1", "alpha record"));
    let refused = kit.read("kit/plain.md#p1", 4_000).err();
    assert_eq!(
        refused,
        Some(Refusal::Place { pointer: "kit/plain.md#p1".to_owned(), available: "no places".to_owned() })
    );
    Ok(())
}

#[test]
fn a_missing_place_is_refused_with_the_range_that_exists() -> Tested {
    let (kit, _) = kit()?;
    let page = kit.read("kit/report.pdf#p9", 4_000).err();
    assert_eq!(page, Some(Refusal::Place { pointer: "kit/report.pdf#p9".to_owned(), available: "p1-p2".to_owned() }));
    let said = page.map_or_default(|refusal| refusal.to_string());
    assert_eq!(said, "`kit/report.pdf#p9` names no place: the document holds p1-p2");
    let sheet = kit.read("kit/book.xlsx#sheet/Missing", 4_000).err();
    assert_eq!(
        sheet,
        Some(Refusal::Place {
            pointer: "kit/book.xlsx#sheet/Missing".to_owned(),
            available: "sheet/Sales, sheet/Costs".to_owned(),
        })
    );
    let slide = kit.read("kit/deck.pptx#s2", 4_000).err();
    assert_eq!(slide, Some(Refusal::Place { pointer: "kit/deck.pptx#s2".to_owned(), available: "s1, s3".to_owned() }));
    let one = kit.read("kit/one.pdf#p2", 4_000).err();
    assert_eq!(one, Some(Refusal::Place { pointer: "kit/one.pdf#p2".to_owned(), available: "p1".to_owned() }));
    Ok(())
}

fn hostile(seeded: &mut Seeded) -> String {
    let parts = [
        "kit",
        "report.pdf",
        "plain.md",
        "#p1",
        "#p2",
        "#s3",
        "#sheet/Sales",
        "#sheet/",
        "/",
        "#",
        ":",
        "1-2",
        "-",
        "0",
        "p",
        "s",
        "\u{1f600}",
        "\u{0}",
    ];
    let count = seeded.below(MOST_ADDRESS);
    let pick = |random: &mut Seeded| {
        let at = usize::try_from(random.below(u64::try_from(parts.len()).unwrap_or(1))).unwrap_or(0);
        parts.get(at).copied().unwrap_or("")
    };
    (0..count).map(|_| pick(seeded)).collect()
}

#[test]
fn hostile_addresses_are_read_or_refused() -> Tested {
    let (kit, _) = kit()?;
    let mut seeded = Seeded::new(0x6d36_0300);
    for case in 0..500 {
        let pointer = hostile(&mut seeded);
        match shaped(&kit, &pointer, &View::Lines, 100) {
            Ok(lines) => assert_ne!(lines.at.as_str(), "", "case {case}: {pointer:?}"),
            Err(refusal) => assert_ne!(refusal.to_string().as_str(), "", "case {case}: {pointer:?}"),
        }
    }
    Ok(())
}

fn unplaced_marks(bytes: &[u8]) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut from = Reader::new(bytes);
    let mut to = Writer::default();
    while !from.is_empty() {
        let kind = from.byte()?;
        let first = from.number()?;
        let last = from.number()?;
        let title = from.text()?.to_owned();
        match from.byte()? {
            0 => {}
            1 | 2 => {
                from.number()?;
            }
            3 => {
                from.text()?;
            }
            _ => return Err("a mark holds an unknown place".into()),
        }
        from.byte()?;
        to.byte(kind);
        to.number(first);
        to.number(last);
        to.text(&title);
    }
    Ok(to.finish())
}

fn set_marks(contents: &mut [u8], row: u32, offset: u64) -> Result<(), Box<dyn std::error::Error>> {
    let index = usize::try_from(row)?;
    let from = index.saturating_mul(60);
    let to = index.saturating_add(1).saturating_mul(60);
    let bytes = contents.get_mut(from..to).ok_or("content row")?;
    bytes.get_mut(44..52).ok_or("marks offset")?.copy_from_slice(&offset.to_le_bytes());
    Ok(())
}

fn old_text(kit: &Kit, id: u64) -> Result<(Packed, std::path::PathBuf), Box<dyn std::error::Error>> {
    let io = kit.collection.patient();
    let path = kit.collection.folder().join(text_name(id));
    let container = Container::open(io, &path)?;
    let texts = sift_index::texts::Texts::open(io, &path)?;
    let count = texts.hashes().count();
    let sections: Vec<(String, Vec<u8>)> = TEXT_TAGS
        .iter()
        .map(|tag| Ok(((*tag).to_owned(), container.whole(io, tag)?)))
        .collect::<Result<_, Failure>>()?;
    let find = |tag: &str| -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        Ok(sections.iter().find(|(name, _)| name == tag).map_or_else(Vec::new, |(_, bytes)| bytes.clone()))
    };
    let before = find("marks")?;
    let mut contents = find("contents")?;
    let mut marks = Vec::new();
    for number in 0..count {
        let content = texts.content(io, number)?.ok_or("content")?;
        let from = usize::try_from(content.marks.start)?;
        let to = usize::try_from(content.marks.end)?;
        let slice = before.get(from..to).ok_or("marks range")?;
        let offset = u64::try_from(marks.len())?;
        marks.extend(unplaced_marks(slice)?);
        set_marks(&mut contents, number, offset)?;
    }
    let end = u64::try_from(marks.len())?;
    set_marks(&mut contents, count, end)?;
    let sections: Vec<(String, Vec<u8>)> = sections
        .into_iter()
        .map(|(tag, mut bytes)| {
            if tag == "counts" {
                bytes.last_mut().into_iter().for_each(|last| *last = 2);
            }
            if tag == "marks" {
                bytes.clone_from(&marks);
            }
            if tag == "contents" {
                bytes.clone_from(&contents);
            }
            (tag, bytes)
        })
        .collect();
    let borrowed: Vec<Tagged<'_>> =
        sections.iter().map(|(tag, bytes)| Tagged { tag: tag.as_str(), bytes: bytes.as_slice() }).collect();
    Ok((packed(&borrowed), path))
}

#[test]
fn a_store_of_the_format_before_opens_and_answers_without_places() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("old.md", "# Old\n\nzebra old");
    kit.sync()?;
    let segment = kit.collection.snapshot().manifest().segments.first().ok_or("segment")?.clone();
    let (old, path) = old_text(&kit, segment.id)?;
    Files::remove(kit.files.as_ref(), &path)?;
    kit.files.write(&path, &old.bytes)?;
    let mut manifest = kit.collection.snapshot().manifest().clone();
    manifest.number = manifest.number.saturating_add(1);
    manifest.format = PRIOR;
    if let Some(held) = manifest.segments.iter_mut().find(|held| held.id == segment.id) {
        held.text = old.imprint;
    }
    publish(kit.files.as_ref(), kit.collection.folder(), &manifest)?;
    let files = Arc::clone(&kit.files);
    let reopened = kit.again(&files)?;
    assert_eq!(reopened.collection.snapshot().manifest().format, PRIOR);
    assert_eq!(reopened.found("zebra")?, ["kit/old.md:1-3"]);
    let hit = reopened.search("zebra", 4_000)?.hits.first().cloned().ok_or("hit")?;
    assert_eq!(hit.under, "Old");
    assert_eq!(shown_lines(&reopened, "kit/old.md", &View::Outline)?, ["1-3 # Old"]);
    let missing = reopened.read("kit/old.md#p1", 4_000).err();
    assert_eq!(
        missing,
        Some(Refusal::Place { pointer: "kit/old.md#p1".to_owned(), available: "no places".to_owned() })
    );
    reopened.tree.put("new.md", "# New\n\nzebra new");
    reopened.sync()?;
    assert_eq!(reopened.collection.snapshot().manifest().format, FORMAT);
    Ok(())
}

#[test]
fn the_golden_answers_show_the_place() -> Tested {
    let (kit, _) = kit()?;
    let found = kit.search("first", 4_000)?;
    let hit = found.hits.first().ok_or("hit")?;
    let page = kit.read("kit/report.pdf#p2", 4_000)?;
    let outline = shown_lines(&kit, "kit/report.pdf", &View::Outline)?;
    let shown = format!(
        "hit {}\nunder {}\n{}\n\nread {}\n{}\n\noutline\n{}\n",
        hit.at,
        hit.under,
        hit.text,
        page.at,
        page.text,
        outline.join("\n")
    );
    assert_golden(Path::new(env!("CARGO_MANIFEST_DIR")), "place-answers.txt", &shown);
    Ok(())
}
