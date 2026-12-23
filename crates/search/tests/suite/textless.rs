use std::sync::Arc;
use std::time::Duration;

use sift_core::fields::FieldValue;
use sift_core::text::Kind;
use sift_core::time::Deadline;
use sift_search::answer::{LinesHeld, Refusal};
use sift_search::read::{Excerpt, View, read};
use sift_testkit::converter::{Body, Converter, ConverterFake, Piece, Readout, nest};
use sift_testkit::kit::Kit;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn waiting(pages: &str, bare: &str, text: &[&str]) -> Vec<Readout> {
    let fields = [("pages", pages), ("pages_without_text", bare)];
    vec![Readout {
        fields: fields.map(|(name, value)| FieldValue { name: name.to_owned(), value: value.to_owned() }).to_vec(),
        ..Readout::of(text.iter().map(|text| paragraph(text)).collect())
    }]
}

fn paragraph(text: &str) -> Piece {
    Piece { kind: Kind::Paragraph, text: text.to_owned(), place: None, marked: false }
}

fn kit() -> Result<Kit, Box<dyn std::error::Error>> {
    let fake = Arc::new(ConverterFake::new());
    fake.supporting("png", "picture", 1);
    fake.supporting("pdf", "paged", 1);
    nest(&fake, "quay.png", waiting("1", "1", &[]));
    nest(&fake, "scan.pdf", waiting("5", "3", &[]));
    nest(&fake, "partly.pdf", waiting("2", "1", &["one line"]));
    nest(&fake, "blank.pdf", waiting("2", "0", &[]));
    let mut kit = Kit::new()?;
    let held: Arc<dyn Converter> = fake;
    kit.converter = Some(held);
    for name in ["quay.png", "scan.pdf", "partly.pdf", "blank.pdf"] {
        kit.tree.put(name, name);
    }
    kit.tree.put("empty.md", "");
    let report = kit.sync()?;
    assert_eq!((report.added, report.failures), (5, 0), "{:?}", report.failed);
    Ok(kit)
}

fn said(kit: &Kit, pointer: &str, shape: &View) -> Option<String> {
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let refused = read(&kit.scopes(), pointer, Excerpt { shape, size: 4_000, fields: &[] }, deadline).err();
    refused.map(|refusal| refusal.to_string())
}

#[test]
fn a_document_whose_pages_hold_no_text_says_that_they_wait_for_the_reading_model() -> Tested {
    let kit = kit()?;
    let one = "`kit/quay.png` holds no text yet: 1 page waits for the reading model";
    let more = "`kit/scan.pdf` holds no text yet: 3 pages wait for the reading model";
    for (path, wanted) in [("kit/quay.png", one), ("kit/scan.pdf", more)] {
        for part in ["", ":1-1", ":7-9", "#p1", "#p1:1-2"] {
            let pointer = format!("{path}{part}");
            assert_eq!(said(&kit, &pointer, &View::Lines).as_deref(), Some(wanted), "{pointer}");
        }
        assert_eq!(said(&kit, path, &View::Outline).as_deref(), Some(wanted), "the outline of {path}");
        assert_eq!(said(&kit, path, &View::Find("quay".to_owned())).as_deref(), Some(wanted), "a text in {path}");
    }
    Ok(())
}

#[test]
fn a_document_without_text_and_without_pages_says_that_it_is_empty() -> Tested {
    let kit = kit()?;
    for path in ["kit/empty.md", "kit/blank.pdf"] {
        let wanted = format!("`{path}` is empty: it holds no text to read");
        assert_eq!(said(&kit, path, &View::Lines), Some(wanted), "{path}");
    }
    Ok(())
}

#[test]
fn a_note_of_nothing_but_blank_lines_is_empty_and_one_with_a_single_sign_is_not() -> Tested {
    let kit = Kit::new()?;
    for (path, text) in
        [("lines.md", "\n\n  \n\t\n"), ("space.txt", " "), ("rule.md", "\n\n---\n"), ("dot.txt", "\n.\n")]
    {
        kit.tree.put(path, text);
    }
    kit.sync()?;
    for path in ["kit/lines.md", "kit/space.txt"] {
        let wanted = format!("`{path}` is empty: it holds no text to read");
        for part in ["", ":1-1", ":7-9"] {
            assert_eq!(said(&kit, &format!("{path}{part}"), &View::Lines).as_ref(), Some(&wanted), "{path}{part}");
        }
        assert_eq!(said(&kit, path, &View::Outline).as_ref(), Some(&wanted), "the outline of {path}");
    }
    assert_eq!(kit.read("kit/rule.md", 4_000)?.text, "\n\n---");
    assert_eq!(kit.read("kit/dot.txt", 4_000)?.text, "\n.");
    assert_eq!(kit.read("kit/dot.txt:1-1", 4_000)?.text, "");
    Ok(())
}

#[test]
fn a_file_refused_inside_another_gives_its_own_reason_until_it_can_be_read_or_is_gone() -> Tested {
    let (fake, mut kit) = (Arc::new(ConverterFake::new()), Kit::new()?);
    fake.supporting("zip", "packed", 1);
    let held: Arc<dyn Converter> = Arc::<ConverterFake>::clone(&fake);
    kit.converter = Some(held);
    let named = |name: &str, body: Body| Readout { name: name.to_owned(), body, ..Readout::of(Vec::new()) };
    let torn = |name: &str, reason: &str| named(name, Body::Refused(reason.to_owned()));
    let told = |from: &Kit, name: &str| said(from, &format!("kit/quay.zip#{name}"), &View::Lines);
    let unread =
        |name: &str, reason: &str| Some(format!("`kit/quay.zip#{name}` could not be read at the last sync: {reason}"));
    let unheld =
        |name: &str| Some(format!("no document `kit/quay.zip#{name}` is held: take the pointer from a search hit"));
    let list = || Readout::of(vec![paragraph("two pictures")]);
    let first = vec![list(), torn("one.png", "is damaged"), torn("two.png", "is cut short")];
    let second = vec![list(), named("one.png", Body::Blocks(vec![paragraph("a ferry")]))];
    nest(&fake, "quay.zip", first);
    kit.tree.put("quay.zip", "first bytes");
    for failures in [2, 1] {
        assert_eq!(kit.sync()?.failures, failures);
        assert_eq!(told(&kit, "one.png"), unread("one.png", "is damaged"));
        assert_eq!(told(&kit, "two.png"), unread("two.png", "is cut short"));
        assert_eq!(told(&kit, "one.png:2-3"), unread("one.png", "is damaged"));
        assert_eq!(told(&kit, "three.png"), unheld("three.png"));
    }
    nest(&fake, "quay.zip", second);
    kit.tree.put("quay.zip", "second bytes");
    let mended = kit.sync()?;
    assert_eq!((mended.failures, mended.added, mended.removed), (0, 1, 0));
    assert_eq!(kit.read("kit/quay.zip#one.png", 4_000)?.text, "a ferry");
    assert_eq!(told(&kit, "two.png"), unheld("two.png"));
    Ok(())
}

#[test]
fn a_document_with_text_is_read_and_its_lines_past_the_end_are_refused_as_such_whatever_its_pages_hold() -> Tested {
    let kit = kit()?;
    assert_eq!(kit.read("kit/partly.pdf", 4_000)?.text, "one line");
    let past = "kit/partly.pdf:2-3";
    assert_eq!(kit.read(past, 4_000).err(), Some(Refusal::Past { pointer: past.to_owned(), held: LinesHeld::UpTo(1) }));
    Ok(())
}
