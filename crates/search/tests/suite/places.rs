use std::ops::RangeInclusive;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::place::Place;
use sift_core::text::Kind;
use sift_core::time::Deadline;
use sift_search::answer::{Learned, Lines, LinesHeld, Refusal, Request};
use sift_search::read::{Excerpt, View, read};
use sift_search::search;
use sift_testkit::converter::{Converter, ConverterFake, Piece, script};
use sift_testkit::golden::assert_golden;
use sift_testkit::kit::Kit;
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

const MOST_ADDRESS: u64 = 14;

fn text_piece(kind: Kind, text: &str, place: Option<Place>) -> Piece {
    Piece { kind, text: text.to_owned(), place, marked: false }
}

fn paged() -> Vec<Piece> {
    vec![
        text_piece(Kind::Heading(1), "Report", Some(Place::Page(1))),
        text_piece(Kind::Paragraph, "alpha on the first page", Some(Place::Page(1))),
        text_piece(Kind::Heading(2), "Second", Some(Place::Page(2))),
        text_piece(Kind::Paragraph, "beta on the second page", Some(Place::Page(2))),
    ]
}

fn slides() -> Vec<Piece> {
    vec![
        text_piece(Kind::Heading(1), "Intro", Some(Place::Slide(1))),
        text_piece(Kind::Paragraph, "slide one opens", Some(Place::Slide(1))),
        text_piece(Kind::Heading(1), "End", Some(Place::Slide(3))),
        text_piece(Kind::Paragraph, "slide three closes omega", Some(Place::Slide(3))),
    ]
}

fn tabled(name: &str, rows: RangeInclusive<u32>, heading: &str, text: &str) -> [Piece; 2] {
    let place = Place::Sheet { name: name.to_owned(), first: *rows.start(), last: *rows.end() };
    [text_piece(Kind::Heading(1), heading, Some(place.clone())), text_piece(Kind::Paragraph, text, Some(place))]
}

fn sheets() -> Vec<Piece> {
    [tabled("Sales", 1..=3, "Sales", "units sold alpha"), tabled("Costs", 1..=2, "Costs", "rent costs beta")].concat()
}

fn ledger() -> Vec<Piece> {
    [
        tabled("Ledger", 1..=65, "Early", "early entries gamma"),
        tabled("Ledger", 66..=129, "Middle", "middle entries delta"),
        tabled("Ledger", 130..=193, "Late", "late entries sigma"),
    ]
    .concat()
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
    script(&fake, "ledger.xlsx", ledger());
    script(&fake, "scan.pdf", scanned());
    script(&fake, "one.pdf", single());
    let mut kit = Kit::new()?;
    let held: Arc<dyn Converter> = Arc::<ConverterFake>::clone(&fake);
    kit.converter = Some(held);
    kit.tree.put("report.pdf", "paged report");
    kit.tree.put("deck.pptx", "slides");
    kit.tree.put("book.xlsx", "workbook");
    kit.tree.put("ledger.xlsx", "ledger");
    kit.tree.put("scan.pdf", "scanned");
    kit.tree.put("one.pdf", "single");
    kit.tree.put("plain.md", "# Plain\n\nalpha plain");
    kit.tree.put("record.jsonl", "{\"id\": \"p1\", \"text\": \"alpha record\"}\n");
    let report = kit.sync()?;
    assert_eq!((report.failures, report.added), (0, 8), "{:?}", report.failed);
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
    assert_eq!(first_hit.text, "Report\n\nalpha on the first page\n");
    let second = kit.search("second", 4_000)?;
    let second_hit = second.hits.first().ok_or("second hit")?;
    assert_eq!((second_hit.at.as_str(), second_hit.under.as_str()), ("kit/report.pdf:5-7", "p2 > Report > Second"));
    let slide = kit.search("omega", 4_000)?;
    let slide_hit = slide.hits.first().ok_or("slide hit")?;
    assert_eq!((slide_hit.at.as_str(), slide_hit.under.as_str()), ("kit/deck.pptx:5-7", "s3 > End"));
    let sheet = kit.search("rent", 4_000)?;
    let sheet_hit = sheet.hits.first().ok_or("sheet hit")?;
    assert_eq!((sheet_hit.at.as_str(), sheet_hit.under.as_str()), ("kit/book.xlsx:5-7", "sheet/Costs/1-2 > Costs"));
    let scan = kit.search("scanned", 4_000)?;
    let scan_hit = scan.hits.first().ok_or("scan hit")?;
    assert_eq!((scan_hit.at.as_str(), scan_hit.under.as_str()), ("kit/scan.pdf:1-3", "p1"));
    Ok(())
}

#[test]
fn read_returns_a_place_by_lines_and_outline_lists_places() -> Tested {
    let (kit, _) = kit()?;
    let page = kit.read("kit/report.pdf#p2", 4_000)?;
    assert_eq!((page.at.as_str(), page.text.as_str()), ("kit/report.pdf:5-7", "Second\n\nbeta on the second page"));
    let slide = kit.read("kit/deck.pptx#s3", 4_000)?;
    assert_eq!((slide.at.as_str(), slide.text.as_str()), ("kit/deck.pptx:5-7", "End\n\nslide three closes omega"));
    let sheet = kit.read("kit/book.xlsx#sheet/Costs", 4_000)?;
    assert_eq!((sheet.at.as_str(), sheet.text.as_str()), ("kit/book.xlsx:5-7", "Costs\n\nrent costs beta"));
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
            available: "sheet/Sales/1-3, sheet/Costs/1-2".to_owned(),
        })
    );
    let slide = kit.read("kit/deck.pptx#s2", 4_000).err();
    assert_eq!(slide, Some(Refusal::Place { pointer: "kit/deck.pptx#s2".to_owned(), available: "s1, s3".to_owned() }));
    let one = kit.read("kit/one.pdf#p2", 4_000).err();
    assert_eq!(one, Some(Refusal::Place { pointer: "kit/one.pdf#p2".to_owned(), available: "p1".to_owned() }));
    Ok(())
}

#[test]
fn lines_beside_a_place_are_the_documents_lines_within_it() -> Tested {
    let (kit, _) = kit()?;
    let last = kit.read("kit/report.pdf#p2:7-7", 4_000)?;
    assert_eq!((last.at.as_str(), last.text.as_str()), ("kit/report.pdf:7-7", "beta on the second page"));
    let within = kit.read("kit/report.pdf#p2:1-5", 4_000)?;
    assert_eq!((within.at.as_str(), within.text.as_str()), ("kit/report.pdf:5-5", "Second"));
    for outside in ["kit/report.pdf#p2:1-4", "kit/report.pdf#p2:8-9"] {
        let refused = kit.read(outside, 4_000).err();
        let held = LinesHeld::Within { first: 5, last: 7 };
        assert_eq!(refused, Some(Refusal::Past { pointer: outside.to_owned(), held }));
        let said = refused.map_or_default(|refusal| refusal.to_string());
        let told = "asks for lines outside its place, which holds lines 5-7 of the document: ask for lines among them";
        assert_eq!(said, format!("`{outside}` {told}"));
    }
    Ok(())
}

#[test]
fn an_outline_cut_for_size_goes_on_behind_the_lines_it_has_shown() -> Tested {
    let (kit, _) = kit()?;
    let first = shaped(&kit, "kit/report.pdf", &View::Outline, 20)?;
    assert_eq!((first.text.as_str(), first.rest.as_deref()), ("1-3 p1\n1-7 # Report", Some("kit/report.pdf:5-7")));
    let second = shaped(&kit, "kit/report.pdf:5-7", &View::Outline, 20)?;
    assert_eq!((second.text.as_str(), second.rest), ("5-7 p2\n5-7 ## Second", None));
    Ok(())
}

#[test]
fn a_sheet_address_reads_all_its_tables_or_those_whose_rows_overlap() -> Tested {
    let (kit, _) = kit()?;
    let whole = kit.read("kit/ledger.xlsx#sheet/Ledger", 4_000)?;
    let all = "Early\n\nearly entries gamma\n\nMiddle\n\nmiddle entries delta\n\nLate\n\nlate entries sigma";
    assert_eq!((whole.at.as_str(), whole.text.as_str()), ("kit/ledger.xlsx:1-11", all));
    let middle = kit.read("kit/ledger.xlsx#sheet/Ledger/66-100", 4_000)?;
    assert_eq!((middle.at.as_str(), middle.text.as_str()), ("kit/ledger.xlsx:5-7", "Middle\n\nmiddle entries delta"));
    let two = kit.read("kit/ledger.xlsx#sheet/Ledger/65-66", 4_000)?;
    assert_eq!(
        (two.at.as_str(), two.text.as_str()),
        ("kit/ledger.xlsx:1-7", "Early\n\nearly entries gamma\n\nMiddle\n\nmiddle entries delta")
    );
    let one = kit.read("kit/ledger.xlsx#sheet/Ledger/193-900", 4_000)?;
    assert_eq!((one.at.as_str(), one.text.as_str()), ("kit/ledger.xlsx:9-11", "Late\n\nlate entries sigma"));
    Ok(())
}

#[test]
fn a_sheet_address_with_rows_outside_every_table_lists_the_rows_available() -> Tested {
    let (kit, _) = kit()?;
    let past = kit.read("kit/ledger.xlsx#sheet/Ledger/194-900", 4_000).err();
    assert_eq!(
        past,
        Some(Refusal::Place {
            pointer: "kit/ledger.xlsx#sheet/Ledger/194-900".to_owned(),
            available: "sheet/Ledger/1-193".to_owned(),
        })
    );
    let missing = kit.read("kit/ledger.xlsx#sheet/Sales", 4_000).err();
    assert_eq!(
        missing,
        Some(Refusal::Place {
            pointer: "kit/ledger.xlsx#sheet/Sales".to_owned(),
            available: "sheet/Ledger/1-193".to_owned(),
        })
    );
    Ok(())
}

#[test]
fn rows_that_run_backwards_or_start_at_zero_are_no_address_of_a_place() -> Tested {
    let (kit, _) = kit()?;
    for rows in ["9-3", "0-5"] {
        let pointer = format!("kit/ledger.xlsx#sheet/Ledger/{rows}");
        assert_eq!(kit.read(&pointer, 4_000).err(), Some(Refusal::Unknown(pointer)));
    }
    Ok(())
}

#[test]
fn an_outline_and_a_hit_show_the_rows_of_a_sheet() -> Tested {
    let (kit, _) = kit()?;
    let outline = shown_lines(&kit, "kit/ledger.xlsx", &View::Outline)?;
    let expected = [
        "1-3 sheet/Ledger/1-65",
        "1-4 # Early",
        "5-7 sheet/Ledger/66-129",
        "5-8 # Middle",
        "9-11 sheet/Ledger/130-193",
        "9-11 # Late",
    ];
    assert_eq!(outline, expected);
    let found = kit.search("delta", 4_000)?;
    let hit = found.hits.first().ok_or("ledger hit")?;
    assert_eq!((hit.at.as_str(), hit.under.as_str()), ("kit/ledger.xlsx:5-8", "sheet/Ledger/66-129 > Middle"));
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
