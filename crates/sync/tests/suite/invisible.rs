use std::sync::Arc;

use sift_convert::{CONVERT_DEADLINE, Converter, Converters, MEMORY_CAP};
use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_sync::merge::merges;
use sift_testkit::converter::{ConverterFake, script};
use sift_testkit::kit::Kit;
use sift_testkit::programs::CONVERT_WORKER;

use crate::nested::{Tested, rig};
use crate::support::{rows, segments, tag};

const SIGN: &str = "\u{feff}";

fn assert_merged(kit: &Kit, extension: &str) -> Tested {
    for number in 0..23 {
        kit.tree.put(&format!("d{number:02}.{extension}"), &format!("ferry {}", tag(number)));
    }
    assert_eq!(kit.sync()?.failures, 0);
    for _ in 0..2 {
        assert_eq!((merges(&kit.collection)?, segments(kit), rows(kit)), (0, 1, 23));
        assert_eq!(kit.found(&tag(17))?, [format!("kit/d17.{extension}:1-1")]);
        assert_eq!(kit.collection.snapshot().manifest().documents, 24);
    }
    Ok(())
}

#[test]
fn a_page_of_nothing_but_an_invisible_sign_lets_its_segment_be_merged() -> Tested {
    let mut kit = Kit::new()?;
    let clock = Arc::clone(&kit.clock);
    let converters: Arc<dyn Converter> =
        Converters::spawned(&CONVERT_WORKER.found()?, clock, CONVERT_DEADLINE, MEMORY_CAP);
    kit.converter = Some(converters);
    kit.tree.put("blank.html", "<p>&#xFEFF;</p>");
    assert_merged(&kit, "html")
}

#[test]
fn a_heading_of_an_invisible_sign_lets_its_segment_be_merged() -> Tested {
    let (fake, kit): (Arc<ConverterFake>, Kit) = rig()?;
    let piece = |kind| Piece { kind, text: SIGN.to_owned(), place: None, marked: true };
    script(&fake, "blank.aa", vec![piece(Kind::Heading(1))]);
    kit.tree.put("blank.aa", "the bytes");
    assert_merged(&kit, "aa")
}
