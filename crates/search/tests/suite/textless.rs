use std::sync::Arc;
use std::time::Duration;

use sift_core::fields::FieldValue;
use sift_core::text::Kind;
use sift_core::time::Deadline;
use sift_search::answer::{LinesHeld, Refusal};
use sift_search::read::{Excerpt, View, read};
use sift_testkit::converter::{Converter, ConverterFake, Piece, Readout, nest};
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
fn a_document_with_text_is_read_and_its_lines_past_the_end_are_refused_as_such_whatever_its_pages_hold() -> Tested {
    let kit = kit()?;
    assert_eq!(kit.read("kit/partly.pdf", 4_000)?.text, "one line");
    let past = "kit/partly.pdf:2-3";
    assert_eq!(kit.read(past, 4_000).err(), Some(Refusal::Past { pointer: past.to_owned(), held: LinesHeld::UpTo(1) }));
    Ok(())
}
