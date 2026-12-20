use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::place::Place;
use sift_core::text::Kind;
use sift_core::time::Deadline;
use sift_search::answer::{Answer, Learned, Refusal, Request};
use sift_search::read::{Excerpt, View, read};
use sift_search::search;
use sift_testkit::converter::{Converter, ConverterFake, Piece, script};
use sift_testkit::golden::assert_golden;
use sift_testkit::kit::Kit;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn model_piece(kind: Kind, text: &str, place: Place) -> Piece {
    Piece { kind, text: text.to_owned(), place: Some(place), marked: true }
}

fn own_piece(kind: Kind, text: &str, place: Place) -> Piece {
    Piece { kind, text: text.to_owned(), place: Some(place), marked: false }
}

fn marked_kit() -> Result<Kit, Box<dyn std::error::Error>> {
    let fake = Arc::new(ConverterFake::new());
    fake.supporting("pdf", "scanned", 1);
    script(
        &fake,
        "scan.pdf",
        vec![
            model_piece(Kind::Heading(1), "# Scanned", Place::Page(1)),
            model_piece(Kind::Paragraph, "alpha model words", Place::Page(1)),
            own_piece(Kind::Heading(2), "## Native", Place::Page(2)),
            own_piece(Kind::Paragraph, "beta written words", Place::Page(2)),
        ],
    );
    let mut kit = Kit::new()?;
    let held: Arc<dyn Converter> = Arc::<ConverterFake>::clone(&fake);
    kit.converter = Some(held);
    kit.tree.put("scan.pdf", "scanned");
    kit.tree.put("plain.md", "# Plain\n\ngamma plain");
    let report = kit.sync()?;
    assert_eq!((report.failures, report.added), (0, 2), "{:?}", report.failed);
    Ok(kit)
}

fn filtered(kit: &Kit, query: &str, filter: &str) -> Result<Answer, Refusal> {
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let request = Request {
        queries: vec![query.to_owned()],
        filter: Some(filter.to_owned()),
        compact: false,
        ..Request::one(query, 100_000)
    };
    search(&kit.pool, &kit.scopes(), &request, deadline, &Learned::default())
}

fn shaped(kit: &Kit, pointer: &str, shape: &View) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let lines = read(&kit.scopes(), pointer, Excerpt { shape, size: 100_000, fields: &[] }, deadline)?;
    Ok(lines.text.lines().map(str::to_owned).collect())
}

#[test]
fn a_marked_document_says_so_in_search_and_a_filter_keeps_or_excludes_it() -> Tested {
    let kit = marked_kit()?;
    let marked = kit.search("alpha", 4_000)?;
    let marked_hit = marked.hits.first().ok_or("marked hit")?;
    assert_eq!(marked_hit.at, "kit/scan.pdf:1-4");
    assert!(marked_hit.marked);
    let plain = kit.search("beta", 4_000)?;
    let plain_hit = plain.hits.first().ok_or("plain hit")?;
    assert_eq!(plain_hit.at, "kit/scan.pdf:5-7");
    assert!(!plain_hit.marked);
    let unmarked = kit.search("gamma", 4_000)?;
    assert_eq!(unmarked.hits.first().map(|hit| hit.marked), Some(false));
    let kept = filtered(&kit, "words", "marked")?;
    assert_eq!(kept.hits.iter().map(|hit| hit.at.as_str()).collect::<Vec<_>>(), ["kit/scan.pdf:1-4"]);
    assert!(kept.hits.first().is_some_and(|hit| hit.marked));
    let excluded = filtered(&kit, "words", "not marked")?;
    assert_eq!(excluded.hits.iter().map(|hit| hit.at.as_str()).collect::<Vec<_>>(), ["kit/scan.pdf:5-7"]);
    assert!(excluded.hits.first().is_some_and(|hit| !hit.marked));
    assert_eq!(filtered(&kit, "gamma", "marked")?.hits, []);
    let compact = search(
        &kit.pool,
        &kit.scopes(),
        &Request { compact: true, ..Request::one("alpha", 4_000) },
        Deadline::within(kit.clock.as_ref(), Duration::from_secs(30)),
        &Learned::default(),
    )?;
    let compact_hit = compact.hits.first().ok_or("compact hit")?;
    assert!(compact_hit.marked && compact_hit.text.is_empty());
    Ok(())
}

#[test]
fn read_and_outline_mark_the_lines_a_model_read_while_unmarked_lines_stay_as_before() -> Tested {
    let kit = marked_kit()?;
    let whole = kit.read("kit/scan.pdf", 100_000)?;
    assert_eq!(whole.text, "~ # Scanned\n\n~ alpha model words\n\n## Native\n\nbeta written words");
    let native = kit.read("kit/scan.pdf:5-7", 100_000)?;
    assert_eq!(native.text, "## Native\n\nbeta written words");
    let found = shaped(&kit, "kit/scan.pdf", &View::Find("alpha".to_owned()))?;
    assert_eq!(found, ["~ 3: alpha model words"]);
    let outline = shaped(&kit, "kit/scan.pdf", &View::Outline)?;
    assert_eq!(outline, ["~ 1-3 p1", "~ 1-7 # Scanned", "5-7 p2", "5-7 ## Native"]);
    let plain = kit.read("kit/plain.md", 100_000)?;
    assert_eq!(plain.text, "# Plain\n\ngamma plain");
    assert_eq!(shaped(&kit, "kit/plain.md", &View::Outline)?, ["1-3 # Plain"]);
    Ok(())
}

#[test]
fn the_golden_answers_show_the_mark() -> Tested {
    let kit = marked_kit()?;
    let found = kit.search("alpha", 4_000)?;
    let hit = found.hits.first().ok_or("hit")?;
    let page = kit.read("kit/scan.pdf", 4_000)?;
    let outline = shaped(&kit, "kit/scan.pdf", &View::Outline)?;
    let shown = format!(
        "hit {}\nmark {}\nunder {}\n{}\n\nread {}\n{}\n\noutline\n{}\n",
        hit.at,
        hit.marked,
        hit.under,
        hit.text,
        page.at,
        page.text,
        outline.join("\n")
    );
    assert_golden(Path::new(env!("CARGO_MANIFEST_DIR")), "mark-answers.txt", &shown);
    Ok(())
}
