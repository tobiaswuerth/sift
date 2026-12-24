use std::sync::Arc;
use std::time::Duration;

use sift_core::place::Place;
use sift_core::text::Kind;
use sift_core::time::Deadline;
use sift_search::answer::{Learned, Lines, Refusal, Request};
use sift_search::read::{Excerpt, View, read};
use sift_search::search;
use sift_testkit::converter::{Converter, ConverterFake, Piece, script};
use sift_testkit::kit::Kit;

type Tested = Result<(), Box<dyn std::error::Error>>;

const HELD: &str = "kit/scan.pdf";

fn piece(kind: Kind, text: &str, place: Place) -> Piece {
    Piece { kind, text: text.to_owned(), place: Some(place), marked: false }
}

fn read_by_a_model(kind: Kind, text: &str, place: Place) -> Piece {
    Piece { marked: true, ..piece(kind, text, place) }
}

fn sheet(name: &str, first: u32, last: u32) -> Place {
    Place::Sheet { name: name.to_owned(), first, last }
}

fn converted(pieces: Vec<Piece>) -> Result<Kit, Box<dyn std::error::Error>> {
    let fake = Arc::new(ConverterFake::new());
    fake.supporting("pdf", "scanned", 1);
    script(&fake, "scan.pdf", pieces);
    let mut kit = Kit::new()?;
    let held: Arc<dyn Converter> = fake;
    kit.converter = Some(held);
    kit.tree.put("scan.pdf", "scanned");
    let report = kit.sync()?;
    assert_eq!((report.failures, report.added), (0, 1), "{:?}", report.failed);
    Ok(kit)
}

fn outlined(kit: &Kit, pointer: &str, size: usize) -> Result<Lines, Refusal> {
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    read(&kit.scopes(), pointer, Excerpt { shape: &View::Outline, size, fields: &[] }, deadline)
}

#[test]
fn the_entries_an_outline_has_for_one_line_are_given_together_or_cut_at_the_size() -> Tested {
    let kit = converted(vec![
        piece(Kind::Heading(1), "Report", Place::Page(1)),
        piece(Kind::Paragraph, "alpha", Place::Page(1)),
        piece(Kind::Heading(2), "Second", Place::Page(2)),
    ])?;
    let first = "1-3 p1\n1-5 # Report";
    let next = "5-5 p2\n5-5 ## Second";
    assert_eq!(outlined(&kit, HELD, 1_000)?.text, format!("{first}\n{next}"));
    let shown = first.len() + 1 + next.len();
    let whole = "kit/scan.pdf:1-5".len() + shown;
    assert_eq!(outlined(&kit, HELD, whole)?.text.len(), shown);
    let one = outlined(&kit, HELD, whole - 1)?;
    assert_eq!((one.text.as_str(), one.rest.as_deref(), one.note), (first, Some("kit/scan.pdf:5-5"), None));
    let cut = outlined(&kit, HELD, 10)?;
    assert_eq!((cut.text.as_str(), cut.rest.as_deref()), ("1-3 p1\n1-5", Some("kit/scan.pdf:5-5")));
    assert_eq!(cut.note.as_deref(), Some("line 1 is cut at the size: its entries in the outline hold 19 bytes"));
    Ok(())
}

#[test]
fn a_hit_and_a_place_that_a_model_read_in_part_carry_the_mark() -> Tested {
    let kit = converted(vec![
        read_by_a_model(Kind::Heading(1), "Scanned", Place::Page(1)),
        read_by_a_model(Kind::Paragraph, "alpha words", Place::Page(1)),
        piece(Kind::Heading(2), "Native", Place::Page(2)),
        piece(Kind::Paragraph, "beta words", Place::Page(2)),
    ])?;
    let asked = |queries: &[&str]| {
        let queries = queries.iter().map(|query| (*query).to_owned()).collect();
        let request = Request { queries, ..Request::one("", 4_000) };
        let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
        search(&kit.pool, &kit.scopes(), &request, deadline, &Learned::default())
    };
    let shown = |queries: &[&str]| -> Result<Vec<String>, Refusal> {
        Ok(asked(queries)?.hits.iter().map(|hit| format!("{} {}", hit.at, hit.marked)).collect())
    };
    assert_eq!(shown(&["beta"])?, ["kit/scan.pdf:5-7 false"]);
    assert_eq!(shown(&["words"])?, ["kit/scan.pdf:1-7 true"]);
    assert_eq!(shown(&["beta", "words"])?, ["kit/scan.pdf:1-7 true"]);
    assert_eq!(outlined(&kit, "kit/scan.pdf:1-1", 1_000)?.text, "~ 1-3 p1\n~ 1-7 # Scanned");
    Ok(())
}

fn refused(kit: &Kit, pointer: &str) -> String {
    outlined(kit, pointer, 100).err().map_or_else(String::new, |refusal| refusal.to_string())
}

#[test]
fn the_places_a_document_holds_are_named_with_their_gaps_and_sheet_by_sheet() -> Tested {
    let places = [Place::Page(1), Place::Page(3), sheet("Sales", 1, 2), sheet("Sales", 3, 4), sheet("Costs", 1, 2)];
    let kit = converted(places.map(|place| piece(Kind::Paragraph, "alpha", place)).to_vec())?;
    assert_eq!(
        refused(&kit, "kit/scan.pdf#p2"),
        "`kit/scan.pdf#p2` names no place: the document holds p1, p3, sheet/Sales/1-4, sheet/Costs/1-2"
    );
    Ok(())
}

#[test]
fn a_refusal_names_twenty_places_and_counts_the_rest_and_repeats_only_the_beginning_of_a_pointer() -> Tested {
    let long = "n".repeat(400);
    let named = |number: u32| match number {
        0 => sheet(&long, 1, 2),
        _ => Place::Page(number * 2),
    };
    let kit = converted((0..30).map(|number| piece(Kind::Paragraph, "alpha", named(number))).collect())?;
    let told = refused(&kit, "kit/scan.pdf#p1");
    assert!(told.ends_with("p36, p38 and 10 more"), "{told}");
    assert!(told.len() < 400 && told.contains("nnn\u{2026}, p2, p4"), "{told}");
    let asked = refused(&kit, &format!("kit/scan.pdf#sheet/{}", "x".repeat(5_000)));
    assert!(asked.len() < 1_400 && asked.starts_with("`kit/scan.pdf#sheet/xxx"), "{asked}");
    for wrong in ["kit/", "nowhere", "else/"] {
        let short = refused(&kit, &format!("{wrong}{}", "y".repeat(5_000)));
        assert!(short.len() < 1_200, "{short}");
    }
    Ok(())
}
