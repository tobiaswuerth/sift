use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_convert::{Allotment, Chooser, ConvertFault, Converter, ConverterKind, TurnEnd, Unfolding};
use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::converting::Sent;
use sift_proto::readout::{Body, Readout};
use sift_testkit::converter::{
    ConverterFake, FileCall, FilingConverter, Trouble, allot, change, entered, nest, read_file, read_whole, script,
    stop_on, turn_after,
};

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn the_fake_converter_knows_its_kinds_and_answers_blocks_or_refusals() -> Tested {
    let fake = ConverterFake::default();
    assert_eq!(fake.calls(), Vec::<String>::new());
    fake.supporting("aa", "alpha", 1);
    assert_eq!(fake.kind("x.aa"), Some(ConverterKind { name: "alpha".to_owned(), version: 1, nests: false }));
    change(&fake, "zz", 2);
    fake.release();
    fake.hold();
    fake.release();
    assert!(!entered(&fake));
    change(&fake, "aa", 3);
    assert_eq!(fake.kind("x.aa").map(|kind| kind.version), Some(3));
    let blocks = read_whole(&fake, "x.aa", b"hello".to_vec()).map_err(|fault| fault.to_string())?;
    assert_eq!(
        blocks,
        Readout::whole(vec![Piece { kind: Kind::Paragraph, text: "hello".to_owned(), place: None, marked: false }])
    );
    assert_eq!(fake.calls(), ["x.aa"]);
    fake.behaving(Trouble::Fails("no".to_owned()));
    assert_eq!(read_whole(&fake, "x.aa", Vec::new()).err(), Some(ConvertFault::Refused("no".to_owned())));
    Ok(())
}

fn inside(name: &str, text: &str) -> Readout {
    Readout {
        name: name.to_owned(),
        fields: Vec::new(),
        body: Body::Blocks(vec![Piece { kind: Kind::Paragraph, text: text.to_owned(), place: None, marked: false }]),
        to_read: Vec::new(),
        source: None,
    }
}

#[test]
fn nest_makes_the_kind_nesting_and_the_fake_answer_the_scripted_readouts() -> Tested {
    let fake = ConverterFake::default();
    fake.supporting("aa", "alpha", 4);
    fake.supporting("bb", "beta", 1);
    let answer = vec![
        inside("", "outer"),
        inside("one.md", "inner"),
        Readout {
            name: "two.bin".to_owned(),
            fields: Vec::new(),
            body: Body::Raw(vec![1, 2]),
            to_read: Vec::new(),
            source: None,
        },
    ];
    nest(&fake, "PACK.AA", answer.clone());
    assert_eq!(fake.kind("pack.aa"), Some(ConverterKind { name: "alpha".to_owned(), version: 4, nests: true }));
    assert_eq!(fake.kind("x.bb"), Some(ConverterKind { name: "beta".to_owned(), version: 1, nests: false }));
    assert_eq!(read_whole(&fake, "PACK.AA", b"ignored".to_vec()).map_err(|fault| fault.to_string())?, answer);
    assert_eq!(fake.calls(), ["PACK.AA"]);
    Ok(())
}

#[test]
fn nest_with_a_name_of_an_unknown_extension_leaves_the_kinds_alone() -> Tested {
    let fake = ConverterFake::default();
    fake.supporting("aa", "alpha", 4);
    let answer = vec![inside("", "outer")];
    nest(&fake, "pack.zz", answer.clone());
    assert_eq!(fake.kind("aa"), None);
    assert_eq!(fake.kind("pack.aa"), Some(ConverterKind { name: "alpha".to_owned(), version: 4, nests: false }));
    assert_eq!(fake.kind("pack.zz"), None);
    assert_eq!(read_whole(&fake, "pack.zz", Vec::new()).map_err(|fault| fault.to_string())?, answer);
    Ok(())
}

#[test]
fn a_file_without_a_script_is_answered_with_its_bytes_as_text() -> Tested {
    let fake = ConverterFake::default();
    fake.supporting("aa", "alpha", 1);
    nest(&fake, "pack.aa", vec![inside("", "outer")]);
    let other = read_whole(&fake, "other.aa", "caf\u{e9}".as_bytes().to_vec()).map_err(|fault| fault.to_string())?;
    assert_eq!(other, vec![inside("", "caf\u{e9}")]);
    Ok(())
}

#[test]
fn script_answers_one_unnamed_readout_of_blocks() -> Tested {
    let fake = ConverterFake::default();
    let blocks = vec![Piece { kind: Kind::Code, text: "x".to_owned(), place: None, marked: true }];
    script(&fake, "a.aa", blocks.clone());
    assert_eq!(read_whole(&fake, "a.aa", Vec::new()).map_err(|fault| fault.to_string())?, Readout::whole(blocks));
    Ok(())
}

#[test]
fn the_filing_converter_notes_the_files_it_is_named_and_converts_bytes_through_its_fake() -> Tested {
    let inner = Arc::new(ConverterFake::new());
    inner.supporting("aa", "alpha", 1);
    let filing = FilingConverter::new(Arc::clone(&inner));
    assert_eq!(filing.kind("x.aa").map(|kind| kind.name), Some("alpha".to_owned()));
    let less = Allotment { memory: 9, patience: Duration::from_millis(7) };
    allot(&inner, less);
    assert_eq!(filing.allotment(), less);
    let sent = read_whole(&filing, "x.aa", b"sent".to_vec()).map_err(|fault| fault.to_string())?;
    assert_eq!(
        sent,
        Readout::whole(vec![Piece { kind: Kind::Paragraph, text: "sent".to_owned(), place: None, marked: false }])
    );
    assert_eq!(filing.located(), []);
    let named = read_file(&filing, "x.aa", Path::new("lying/x.aa"), 9).map_err(|fault| fault.to_string())?;
    assert_eq!(
        named,
        Readout::whole(vec![Piece { kind: Kind::Paragraph, text: String::new(), place: None, marked: false }])
    );
    assert_eq!(
        filing.located(),
        [FileCall { name: "x.aa".to_owned(), path: Path::new("lying").join("x.aa"), size: 9 }]
    );
    Ok(())
}

#[test]
fn the_fake_answers_a_file_named_by_its_path_with_that_path_as_text() -> Tested {
    let fake = ConverterFake::default();
    let read = read_file(&fake, "x.aa", Path::new("quay.aa"), 9).map_err(|fault| fault.to_string())?;
    let text = "quay.aa".to_owned();
    assert_eq!(read, Readout::whole(vec![Piece { kind: Kind::Paragraph, text, place: None, marked: false }]));
    Ok(())
}

#[test]
fn the_fake_reads_so_many_files_a_turn_and_goes_on_behind_the_last() -> Tested {
    let fake = ConverterFake::default();
    fake.supporting("aa", "alpha", 1);
    let names = ["", "one", "two", "three"];
    nest(&fake, "pack.aa", names.iter().map(|name| inside(name, "text")).collect());
    turn_after(&fake, 2);
    let mut unfolding = Unfolding::default();
    let mut read = Vec::new();
    for _ in 0..2 {
        let end = fake.convert("pack.aa", &Sent::Bytes(Vec::new()), &mut unfolding)?;
        read.push((end, unfolding.inner()));
    }
    let expected = vec![
        (TurnEnd::Paused, vec![inside("one", "text"), inside("two", "text")]),
        (TurnEnd::Read, vec![inside("three", "text")]),
    ];
    assert_eq!((read, unfolding.own()), (expected, Some(inside("", "text"))));
    Ok(())
}

#[test]
fn the_fake_passes_over_a_family_that_is_off_and_stops_where_it_is_told_to() -> Tested {
    let fake = Arc::new(ConverterFake::default());
    fake.supporting("aa", "alpha", 1);
    fake.supporting("bb", "beta", 1);
    nest(&fake, "pack.aa", ["", "one.bb", "two.txt", "three.txt"].iter().map(|name| inside(name, "text")).collect());
    let asked: Arc<dyn Converter> = Arc::<ConverterFake>::clone(&fake);
    let off = Chooser::new(asked, std::iter::once("beta".to_owned()).collect());
    let expected = ["", "two.txt", "three.txt"].map(|name| inside(name, "text"));
    assert_eq!(read_whole(&off, "pack.aa", Vec::new())?, expected);
    let ended = ConvertFault::Ended("ended".to_owned());
    stop_on(&fake, "two.txt", ended.clone());
    let fault = ConvertFault::Inside { path: "two.txt".to_owned(), others: 0, fault: Box::new(ended) };
    assert_eq!(read_whole(&off, "pack.aa", Vec::new()), Err(fault));
    Ok(())
}
