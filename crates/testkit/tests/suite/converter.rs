use sift_convert::{ConvertFault, Converter, ConverterKind};
use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_testkit::converter::{ConverterFake, Trouble};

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
