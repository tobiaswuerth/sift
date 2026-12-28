use std::collections::BTreeSet;
use std::sync::Arc;

use sift_convert::{
    Allotment, Chooser, ConvertFault, Converter, ConverterKind, DRAWING_VERSION, TurnEnd, Unfolding, finish, kind,
};
use sift_proto::converting::Sent;
use sift_proto::readout::Readout;
use sift_testkit::converter::read_whole;

use crate::{ALLOTTED, Tested};

const DRAWN: u64 = 40;

struct Stub {
    broken: Option<ConvertFault>,
}

fn told_off(unfolding: &mut Unfolding) -> Result<TurnEnd, ConvertFault> {
    let families =
        unfolding.terms().unread.iter().map(|name| Readout { name: name.clone(), ..Readout::of(Vec::new()) });
    finish(unfolding, families.collect()).map(|()| TurnEnd::Read)
}

impl Converter for Stub {
    fn kind(&self, name: &str) -> Option<ConverterKind> {
        kind(name)
    }

    fn allotment(&self) -> Allotment {
        ALLOTTED
    }

    fn drawing(&self) -> u64 {
        DRAWN
    }

    fn convert(&self, _name: &str, _sent: &Sent, unfolding: &mut Unfolding) -> Result<TurnEnd, ConvertFault> {
        told_off(unfolding)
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
fn a_chooser_is_allotted_what_its_converter_is_and_draws_as_it_does() {
    let chooser = leaving(&["pdf"]);
    assert_eq!((chooser.allotment(), chooser.drawing()), (ALLOTTED, DRAWN));
}

#[test]
fn the_version_of_the_drawing_rises_with_the_readers_that_draw_pages() -> Tested {
    let version = |name: &str| kind(name).map(|kind| kind.version).ok_or("a kind");
    assert_eq!(DRAWING_VERSION, version("a.pdf")?.saturating_add(version("a.png")?));
    Ok(())
}

#[test]
fn what_is_switched_off_is_told_to_the_converter_with_every_file() -> Tested {
    let chooser = leaving(&["pdf", "zip"]);
    assert_eq!(names(read_whole(&chooser, "note.eml", Vec::new())?), ["pdf", "zip"]);
    assert_eq!(read_whole(&leaving(&[]), "note.eml", Vec::new())?, []);
    Ok(())
}

#[test]
fn a_broken_converter_is_passed_on() {
    let fault = ConvertFault::Ended("gone".to_owned());
    let chooser = Chooser::new(Arc::new(Stub { broken: Some(fault.clone()) }), BTreeSet::new());
    assert_eq!((chooser.broken(), leaving(&[]).broken()), (Some(fault), None));
}
