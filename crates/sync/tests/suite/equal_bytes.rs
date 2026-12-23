use std::time::Duration;

use sift_convert::ConvertFault;
use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_testkit::converter::{ConverterFake, nest, script, stop_on};
use sift_testkit::kit::Kit;

use crate::nested::{Tested, field, fields_of, inner, outer, pack, raw, rig, skipped};

const NOTE: &str = "---\nstatus: open\n---\nbasalt pier\n";
const ROW: &str = "{\"text\": \"slate crane\", \"kind\": \"memo\"}";
const LATE: ConvertFault = ConvertFault::Late(Duration::from_secs(30));

fn both(fake: &ConverterFake, kit: &Kit) {
    fake.supporting("bb", "beta", 1);
    nest(fake, "one.aa", vec![outer("granite outer"), inner("note.md", "basalt note")]);
    let marble = Piece { kind: Kind::Paragraph, text: "marble plain".to_owned(), place: None, marked: false };
    script(fake, "one.bb", vec![marble]);
    for path in ["one.aa", "one.bb"] {
        kit.tree.put(path, "the same bytes");
    }
}

#[test]
fn a_text_renamed_to_another_format_is_read_as_that_format() -> Tested {
    let (_, kit) = rig()?;
    kit.tree.put("n.txt", NOTE);
    kit.sync()?;
    assert_eq!(fields_of(&kit, "n.txt")?, []);
    kit.tree.remove("n.txt");
    kit.tree.put("n.md", NOTE);
    let report = kit.sync()?;
    assert_eq!((report.added, report.removed), (1, 1));
    assert_eq!(fields_of(&kit, "n.md")?, [field("status", "open")]);
    assert_eq!(kit.found("basalt")?, ["kit/n.md:1-4"]);
    Ok(())
}

#[test]
fn files_of_equal_bytes_are_each_read_as_their_own_format() -> Tested {
    let (fake, kit) = rig()?;
    kit.tree.put("a.md", NOTE);
    kit.tree.put("b.txt", NOTE);
    kit.tree.put("row.json", ROW);
    kit.tree.put("rows.jsonl", ROW);
    pack(&fake, &kit, vec![outer("granite"), raw("c.md", NOTE.as_bytes()), raw("d.txt", NOTE.as_bytes())]);
    for _ in 0..2 {
        assert_eq!(kit.sync()?.failures, 0);
        for (path, held) in [("a.md", true), ("b.txt", false), ("pack.aa#c.md", true), ("pack.aa#d.txt", false)] {
            let expected = if held { vec![field("status", "open")] } else { Vec::new() };
            assert_eq!(fields_of(&kit, path)?, expected, "{path}");
        }
        assert_eq!(fields_of(&kit, "row.json")?, []);
        assert_eq!(fields_of(&kit, "rows.jsonl#1")?, [field("kind", "memo")]);
        assert_eq!(kit.found("memo")?, ["kit/row.json:1-1"]);
    }
    Ok(())
}

#[test]
fn files_of_equal_bytes_and_two_converters_keep_the_text_of_their_own() -> Tested {
    let (fake, kit) = rig()?;
    both(&fake, &kit);
    for _ in 0..2 {
        assert_eq!(kit.sync()?.failures, 0);
        assert_eq!(kit.found("granite")?, ["kit/one.aa:1-1"]);
        assert_eq!(kit.found("marble")?, ["kit/one.bb:1-1"]);
        assert_eq!(kit.found("basalt")?, ["kit/one.aa#note.md:1-1"]);
    }
    assert_eq!(fake.calls().len(), 2);
    Ok(())
}

#[test]
fn a_file_one_converter_cannot_read_leaves_its_equal_of_another_converter_whole() -> Tested {
    let (fake, kit) = rig()?;
    both(&fake, &kit);
    stop_on(&fake, "one.bb", LATE);
    for _ in 0..2 {
        assert_eq!(kit.sync()?.failed, [skipped("one.bb", &LATE.to_string())]);
        assert_eq!((kit.found("granite")?.len(), kit.found("basalt")?.len()), (1, 1));
    }
    Ok(())
}
