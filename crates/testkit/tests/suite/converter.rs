use std::path::Path;
use std::sync::Arc;

use sift_convert::{ConvertFault, Converter, ConverterKind};
use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_testkit::converter::{ConverterFake, FileCall, FilingConverter, Trouble};

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn the_fake_converter_knows_its_kinds_and_answers_blocks_or_refusals() -> Tested {
    let fake = ConverterFake::default();
    assert_eq!(fake.calls(), Vec::<String>::new());
    fake.supporting("aa", "alpha", 1);
    assert_eq!(fake.kind("x.aa"), Some(ConverterKind { name: "alpha".to_owned(), version: 1 }));
    fake.changing("zz", 2);
    fake.release();
    fake.hold();
    fake.release();
    assert!(!fake.entered());
    fake.changing("aa", 3);
    assert_eq!(fake.kind("x.aa").map(|kind| kind.version), Some(3));
    let blocks = fake.convert("x.aa", b"hello".to_vec()).map_err(|fault| fault.to_string())?;
    assert_eq!(blocks, [Piece { kind: Kind::Paragraph, text: "hello".to_owned(), place: None, marked: false }]);
    assert_eq!(fake.calls(), ["x.aa"]);
    fake.behaving(Trouble::Fails("no".to_owned()));
    assert_eq!(fake.convert("x.aa", Vec::new()).err(), Some(ConvertFault::Refused("no".to_owned())));
    Ok(())
}

#[test]
fn the_filing_converter_notes_the_files_it_is_named_and_converts_bytes_through_its_fake() -> Tested {
    let inner = Arc::new(ConverterFake::new());
    inner.supporting("aa", "alpha", 1);
    let filing = FilingConverter::new(Arc::clone(&inner));
    assert_eq!(filing.kind("x.aa").map(|kind| kind.name), Some("alpha".to_owned()));
    let sent = filing.convert("x.aa", b"sent".to_vec()).map_err(|fault| fault.to_string())?;
    assert_eq!(sent, [Piece { kind: Kind::Paragraph, text: "sent".to_owned(), place: None, marked: false }]);
    assert_eq!(filing.located(), []);
    let named = filing.convert_file("x.aa", Path::new("lying/x.aa"), 9).map_err(|fault| fault.to_string())?;
    assert_eq!(named, [Piece { kind: Kind::Paragraph, text: String::new(), place: None, marked: false }]);
    assert_eq!(
        filing.located(),
        [FileCall { name: "x.aa".to_owned(), path: Path::new("lying").join("x.aa"), size: 9 }]
    );
    Ok(())
}
