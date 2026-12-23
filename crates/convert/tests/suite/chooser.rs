use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use sift_convert::{Allotment, Chooser, ConvertFault, Converter, ConverterKind, kind};
use sift_proto::message::SkippedFile;
use sift_proto::readout::Readout;

use crate::{ALLOTTED, Tested};

const NAMES: [&str; 7] = ["", "a.pdf", "b.txt", "in.zip", "in.zip/c.txt", "in.zip/deep/d.txt", "e.pdf.txt"];

struct Stub {
    broken: Option<ConvertFault>,
}

fn readouts() -> Vec<Readout> {
    NAMES
        .iter()
        .map(|name| Readout { name: (*name).to_owned(), fields: Vec::new(), ..Readout::of(Vec::new()) })
        .collect()
}

impl Converter for Stub {
    fn kind(&self, name: &str) -> Option<ConverterKind> {
        kind(name)
    }

    fn allotment(&self) -> Allotment {
        ALLOTTED
    }

    fn convert(&self, _name: &str, _bytes: Vec<u8>, _skipped: &[SkippedFile]) -> Result<Vec<Readout>, ConvertFault> {
        Ok(readouts())
    }

    fn convert_file(
        &self,
        _name: &str,
        _file: &Path,
        _size: u64,
        _skipped: &[SkippedFile],
    ) -> Result<Vec<Readout>, ConvertFault> {
        Ok(readouts())
    }

    fn broken(&self) -> Option<ConvertFault> {
        self.broken.clone()
    }
}

fn leaving(left_out: &[&str]) -> Chooser {
    let unread: BTreeSet<String> = left_out.iter().map(|name| (*name).to_owned()).collect();
    Chooser::new(Arc::new(Stub { broken: None }), unread)
}

fn names(readouts: Vec<Readout>) -> Vec<String> {
    readouts.into_iter().map(|readout| readout.name).collect()
}

#[test]
fn a_switched_off_kind_and_a_name_of_no_kind_have_none() {
    let chooser = leaving(&["pdf"]);
    assert_eq!((chooser.kind("a.pdf"), chooser.kind("a.unknown")), (None, None));
}

#[test]
fn a_kind_that_is_read_keeps_its_version_unless_it_holds_others_and_something_is_off() -> Tested {
    assert_eq!(leaving(&["zip"]).kind("a.pdf"), kind("a.pdf"));
    assert_eq!(leaving(&[]).kind("a.eml"), kind("a.eml"));
    let plain = kind("a.eml").ok_or("a kind")?;
    let without = leaving(&["pdf"]).kind("a.eml").ok_or("a kind")?;
    assert_ne!(without.version, plain.version);
    assert_eq!((without.name, without.nests), (plain.name, true));
    assert_eq!(leaving(&["pdf"]).kind("a.eml"), leaving(&["pdf"]).kind("a.eml"));
    let other = leaving(&["pdf", "word"]).kind("a.eml").ok_or("a kind")?;
    assert_ne!(other.version, without.version);
    Ok(())
}

#[test]
fn a_chooser_is_allotted_what_its_converter_is() {
    assert_eq!(leaving(&["pdf"]).allotment(), ALLOTTED);
}

#[test]
fn an_answer_loses_what_is_switched_off_and_what_lies_below_it_and_keeps_the_first() -> Tested {
    let chooser = leaving(&["pdf", "zip"]);
    let wanted = ["", "b.txt", "e.pdf.txt"];
    assert_eq!(names(chooser.convert("note.eml", Vec::new(), &[])?), wanted);
    assert_eq!(names(chooser.convert_file("note.eml", Path::new("note.eml"), 0, &[])?), wanted);
    let every = leaving(&[]);
    assert_eq!(names(every.convert("note.eml", Vec::new(), &[])?), NAMES);
    Ok(())
}

#[test]
fn a_broken_converter_is_passed_on() {
    let fault = ConvertFault::Ended("gone".to_owned());
    let chooser = Chooser::new(Arc::new(Stub { broken: Some(fault.clone()) }), BTreeSet::new());
    assert_eq!((chooser.broken(), leaving(&[]).broken()), (Some(fault), None));
}
